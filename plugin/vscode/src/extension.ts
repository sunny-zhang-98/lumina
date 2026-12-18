import * as vscode from 'vscode'
import { definePlugin, ToolError, type Plugin } from '@lumina-harness/plugin'
import { nodeWebSocket } from './ws-shim'
import { readSelection } from './state'
import { runCommand, type RunCommandArgs } from './command'
import {
  acceptPreview,
  applyEdit,
  closePreviewBy,
  previewNewFile,
  previewWith,
  registerCloseWatcher,
  registerPreviewProvider,
  rejectPreview,
  replaceOnce,
  type EditFileArgs,
} from './edit'
import { subscribe } from './stream'
import {
  appendFile,
  appendTransform,
  createFile,
  deleteFile,
  openFile,
  previewDelete,
  previewSed,
  sedEdit,
  type AppendFileArgs,
  type CreateFileArgs,
  type DeleteFileArgs,
  type OpenFileArgs,
  type SedEditArgs,
} from './files'
/**
 * VSCode 侧的统一插件身份。
 *
 * 工具注册在这一个 `plugin_id` 下 —— 实例（窗口）由 WS 连接区分，
 * 不在这里体现。
 */
export const PLUGIN_ID = 'vscode'

/** 状态栏：让用户随时看到是否连上。 */
let statusItem: vscode.StatusBarItem | undefined
let plugin: Plugin | undefined

export function activate(context: vscode.ExtensionContext): void {
  statusItem = vscode.window.createStatusBarItem(vscode.StatusBarAlignment.Right, 100)
  statusItem.command = 'lumina.connect'
  setOffline()
  statusItem.show()

  context.subscriptions.push(
    statusItem,
    vscode.commands.registerCommand('lumina.setToken', () => setToken(context)),
    vscode.commands.registerCommand('lumina.connect', () => connect(context)),
    vscode.commands.registerCommand('lumina.disconnect', () => disconnect()),
    vscode.commands.registerCommand('lumina.acceptPreview', () => acceptPreview()),
    vscode.commands.registerCommand('lumina.rejectPreview', () => rejectPreview()),
  )

  watchEditor(context)
  registerPreviewProvider(context)
  registerCloseWatcher(context)
  void connect(context)
}

/** 输入框里配令牌。存进 secrets —— 不落 settings.json、不进 git、不参与 Settings Sync。 */
async function setToken(context: vscode.ExtensionContext): Promise<void> {
  const input = await vscode.window.showInputBox({
    title: 'Lumina 插件令牌',
    prompt: '服务端的 PLUGIN_REGISTER_TOKEN。留空则清除已保存的令牌',
    password: true,
    ignoreFocusOut: true,
  })
  // 用户按 Esc 取消 → undefined，什么都不改
  if (input === undefined) return

  if (input === '') {
    await context.secrets.delete('lumina.token')
    vscode.window.showInformationMessage('已清除令牌（服务端不校验令牌时可直接连接）')
  } else {
    await context.secrets.store('lumina.token', input)
    vscode.window.showInformationMessage('令牌已保存，正在重新连接…')
  }
  void connect(context)
}

/** 日志面板。`输出` 面板里选「Lumina」就能看到连接/注册/审批的流水。 */
let output: vscode.OutputChannel | undefined

function log(line: string): void {
  output?.appendLine(`${new Date().toISOString().slice(11, 23)}  ${line}`)
}

function connect(context: vscode.ExtensionContext): void {
  // 令牌只从 secrets 读：它是凭据，不该出现在可被提交的 settings.json 里
  void (async () => {
    // 令牌可选：服务端没配 PLUGIN_REGISTER_TOKEN 时不校验，本地桌面端就是这种情况。
    const token = await context.secrets.get('lumina.token')

    if (!output) output = vscode.window.createOutputChannel('Lumina')

    await plugin?.disconnect()
    plugin = createPlugin()
    plugin.on('status', ({ status, reason }: { status: string; reason?: string }) => {
      log(`连接状态：${status}${reason ? `（${reason}）` : ''}`)
      if (status === 'online') setOnline()
      else if (status === 'offline') setOffline()
    })
    plugin.on('registered', (r: { tools?: unknown[]; rejected?: unknown[] }) => {
      log(`注册成功：工具 ${r.tools?.length ?? 0} 个，被拒 ${r.rejected?.length ?? 0} 个`)
    })
    plugin.on('error', (e: Error) => log(`错误：${e.message}`))
    plugin.on('invoked', (p: { name: string; ok: boolean }) =>
      log(`调用 ${p.name} → ${p.ok ? '成功' : '失败'}`),
    )
    // 宿主先决定了（卡片点了确认/拒绝）→ 关掉插件这边还开着的预览界面
    plugin.on('approvalSettled', (p: { tool_use_id?: string }) => {
      log(`审批已按定论关闭：${p.tool_use_id}`)
      if (p.tool_use_id) closePreviewBy(p.tool_use_id)
    })

    const base = vscode.workspace.getConfiguration('lumina').get<string>('url', 'ws://localhost:3000')

    log(`连接 ${base}…`)
    plugin.connect({
      url: `${base.replace(/\/$/, '')}/api/plugin-ws`,
      token,
      // VSCode 扩展宿主是 Node，用 ws + 适配层，而不是浏览器 WebSocket
      socketFactory: (url) => nodeWebSocket(url),
    })
  })()
}

/**
 * 用户在 diff 标题栏点了按钮 → 把决定送回宿主。
 *
 * 这就是「插件审批通道」：preview 已经把界面弹出来了，用户在哪边点，哪边就
 * 调 `submit_approval`。走 WS 的 `tool.approval.decision` 通知（无响应）。
 */
function submitPreviewDecision(toolUseId: string, approve: boolean): void {
  if (!toolUseId) return
  plugin?.send('tool.approval.decision', { tool_use_id: toolUseId, approved: approve })
}

async function disconnect(): Promise<void> {
  await plugin?.disconnect()
  plugin = undefined
  setOffline()
}

/**
 * 实例 id：取**当前工作目录**（多根工作区取第一个）。
 *
 * 为什么不用随机 id：一个 VS Code 窗口 = 一个工作区 = 一个实例。用工作目录当 id，
 * 重载窗口后还是同一个人，面板上不会堆出一堆同名实例。
 *
 * 必须过一遍协议校验（≤512 字节、无首尾空白、无控制字符）—— 路径本身可能超长或
 * 含换行，那种情况退回随机 id，至少还能连上。
 */
function workspaceInstanceId(): string | undefined {
  const dir = vscode.workspace.workspaceFolders?.[0]?.uri.fsPath
  if (!dir) return undefined
  const ok = dir.length <= 512 && dir.trim() === dir && !/[\u0000-\u001f]/.test(dir)
  return ok ? dir : undefined
}

/**
 * 插件定义。
 */
function createPlugin(): Plugin {
  return definePlugin({
    id: PLUGIN_ID,
    label: currentFileLabel(),
    // 实例 id = 当前工作目录：一个工作区就是「一个实例」（同一个目录重连后
    // 还是同一个身份，不会变成新实例）。
    instanceId: workspaceInstanceId(),
    version: '0.1.0',
    tools: {
      read_selection: {
        chineseName: '读取选区',
        group: '工作区.查看',
        description:
          '用户此刻在编辑器里打开的文件、光标所在的行列，以及选中文本（若有）。' +
          '行号是 0-based。用户说「这里」「这个函数」「我选中的」时，先用它看清指的是哪儿。' +
          '选中的文本超过 2000 字符会被截断。没有打开的编辑器时会报错。',
        parameters: { type: 'object', properties: {} },
        tpl: { args_label: '读取当前选区' },
        run: () => {
          const sel = readSelection()
          if (!sel) throw new ToolError('当前没有打开的编辑器', 'NO_EDITOR')
          return JSON.stringify(sel, null, 2)
        },
      },
      run_command: {
        chineseName: '执行命令',
        group: '工作区.终端',
        description:
          '在工作区根目录（或用 cwd 指定的子目录）执行一条 shell 命令，返回退出码和输出。' +
          '输出超过 8000 字符会被截断（保留头尾）。超时 60 秒。' +
          '适合 ls / git status / grep / 构建和测试。',
        parameters: {
          type: 'object',
          properties: {
            command: { type: 'string', description: '要执行的完整命令' },
            cwd: {
              type: 'string',
              description: '相对工作区根的子目录。缺省在工作区根执行',
            },
          },
          required: ['command'],
        },
        tpl: { args_label: '$ {{ command }}' },
        run: (args) => runCommand(args as RunCommandArgs),
      },
      apply_edit: {
        chineseName: '修改文件',
        group: '工作区.编辑',
        description:
          '修改工作区里的一个文件：把 `old_string` 换成 `new_string`。`old_string` 必须与文件内容完全一致、' +
          '且在文件里唯一出现（空串 = 插到文件开头），`new_string` 为空串表示删除。' +
          '一次只改一处，改多处请多次调用。先读文件再照抄原文，别凭记忆写。' +
          '会先在 VSCode 里打开 diff 供用户确认，确认后才落盘。',
        parameters: {
          type: 'object',
          properties: {
            file: { 
              type: 'string',
              description: 'workspace 相对路径，如 src/main.ts',
              required: true
            },
            old_string: {
              type: 'string',
              description: '要被替换的原文，必须与文件内容完全一致且唯一出现；空串 = 在文件开头插入',
              required: true
            },
            new_string: {
              type: 'string',
              description: '替换成的内容。空串 = 删除' ,
              required: true
            },
          },
          required: ['file', 'old_string', 'new_string'],
        },
        tpl: { args_label: '编辑 {{ file }}' },
        // preview = 发起审批：打开 diff（无副作用）。用户点标题栏按钮时把决定送回宿主。
        preview: async (args, ctx) => {
          log(`收到 preview：apply_edit toolUseId=${ctx.toolUseId}`)
          try {
            const a = args as EditFileArgs
            const { left, right } = await previewWith(
              a.file,
              replaceOnce(a.old_string, a.new_string),
              (accept) => submitPreviewDecision(ctx.toolUseId, accept),
              ctx.toolUseId,
              'Edit',
            )
            log(`preview 完成 apply_edit：left=${left} right=${right}`)
            return { file: a.file, left, right }
          } catch (e) {
            log(`preview 失败 apply_edit：${e instanceof Error ? e.stack : String(e)}`)
            throw e
          }
        },
        // 用户可能看 10 分钟才点按钮，宿主别提前掐断
        invokeTimeoutMs: 600_000,
        run: (args) => applyEdit(args as EditFileArgs),
      },
      open_file: {
        chineseName: '打开文件',
        group: '工作区.浏览',
        description:
          '在编辑器里打开一个文件，并把光标移到指定位置、或选中若干行。' +
          '用户说「打开 xx」「看看 xx」「选中这段」时用它。路径相对于工作区根，不能是绝对路径。' +
          '建议同时给 line 和 text（该行的特征内容）做双重校验：行号对不上时会按内容就近纠正，' +
          '避免基于过期的行号定位到错误的位置。只读操作，不改文件内容。',
        parameters: {
          type: 'object',
          properties: {
            path: { type: 'string', description: '文件路径（相对工作区根），如 src/main.ts' },
            line: {
              type: 'number',
              description: '光标跳到的行号（0-based）。缺省停在文件开头',
            },
            text: {
              type: 'string',
              description:
                '该行的特征内容（子串即可）。与 line 一起做双重校验：行号处对不上就在附近找，' +
                '用于纠正过期的行号。不给 line 时则在全文找第一处',
            },
            selectLines: {
              type: 'number',
              description:
                '从 line 起连续选中多少行。缺省 0 = 只放光标不选。用户说「选中这个函数」时给行数',
            },
          },
          required: ['path'],
        },
        tpl: { args_label: '打开 {{ path }}{% if line %}:{{ line }}{% endif %}' },
        run: (args) => openFile(args as OpenFileArgs),
      },
      create_file: {
        chineseName: '创建文件',
        group: '工作区.编辑',
        description:
          '新建一个文件。文件已存在会报错（要覆盖请用 apply_edit 或 append_file）。' +
          '带 content 时会在编辑器里打开 diff 让用户确认后落盘；不带则直接建一个空文件。',
        parameters: {
          type: 'object',
          properties: {
            path: { type: 'string', description: '要创建的文件路径（相对工作区根）' },
            content: { type: 'string', description: '初始内容。缺省创建空文件' },
            mkdir: { type: 'boolean', description: '自动创建父目录，默认 false' },
          },
          required: ['path'],
        },
        tpl: { args_label: '新建 {{ path }}' },
        preview: async (args, ctx) => {
          const a = args as CreateFileArgs
          // 新建文件不做左右对比（左边没有东西可比）→ 开一个单独的标签页展示
          // 要写入的内容；空文件没有内容可看，返回数据即可。
          if (a.content) {
            await previewNewFile(
              a.path,
              a.content,
              (accept) => submitPreviewDecision(ctx.toolUseId, accept),
              ctx.toolUseId,
              'Create',
            )
          }
          return { path: a.path, content: a.content ?? '', empty: !a.content }
        },
        invokeTimeoutMs: 600_000,
        run: (args) => createFile(args as CreateFileArgs),
      },
      delete_file: {
        chineseName: '删除文件',
        group: '工作区.编辑',
        description:
          '删除一个文件（移入回收站，可从系统回收站找回）。' +
          '只能删文件，不能删目录。文件不存在或路径是目录都会报错。路径相对于工作区根。',
        parameters: {
          type: 'object',
          properties: {
            path: { type: 'string', description: '要删除的文件路径（相对工作区根）' },
          },
          required: ['path'],
        },
        tpl: { args_label: '删除 {{ path }}' },
        preview: async (args, ctx) => {
          const r = await previewDelete(args as DeleteFileArgs)
          // 删除没有 diff 可看 → 用模态确认（preview 里弹，用户点了直接回传决定）
          const pick = await vscode.window.showWarningMessage(
            `Lumina 请求删除文件 \`${(args as DeleteFileArgs).path}\`（将移入回收站）`,
            { modal: true, detail: '可以在系统回收站中还原。' },
            '删除',
          )
          submitPreviewDecision(ctx.toolUseId, pick === "删除")
          return r
        },
        invokeTimeoutMs: 600_000,
        run: (args) => deleteFile(args as DeleteFileArgs),
      },
      append_file: {
        chineseName: '追加文件',
        group: '工作区.编辑',
        description:
          '把内容追加到文件末尾。文件末尾没有换行时会先补一个换行（可用 ensureNewline 关闭）。' +
          '会先打开 diff 供用户确认，确认后才落盘。路径相对于工作区根。',
        parameters: {
          type: 'object',
          properties: {
            path: { type: 'string', description: '文件路径（相对工作区根）' },
            content: { type: 'string', description: '要追加的完整内容' },
            ensureNewline: {
              type: 'boolean',
              description: '文件末尾无换行时先补一个，默认 true',
            },
          },
          required: ['path', 'content'],
        },
        tpl: { args_label: '追加 {{ path }}' },
        preview: async (args, ctx) => {
          const a = args as AppendFileArgs
          await previewWith(
            a.path,
            appendTransform(a),
            (accept) => submitPreviewDecision(ctx.toolUseId, accept),
            ctx.toolUseId,
            'Append',
          )
          return { path: a.path, append: a.content ?? '' }
        },
        invokeTimeoutMs: 600_000,
        run: (args) => appendFile(args as AppendFileArgs),
      },
      sed_edit: {
        chineseName: '正则替换',
        group: '工作区.编辑',
        description:
          '用 JavaScript 正则替换文件内容（sed 式）。pattern 是正则源码，特殊字符需转义；' +
          'replacement 支持 $1 $2 反向引用。flags 常用 "g"（全部替换）、"i"（忽略大小写）。' +
          '匹配到 0 处会报错。会先打开 diff 供用户确认，确认后才落盘。路径相对于工作区根。',
        parameters: {
          type: 'object',
          properties: {
            path: { type: 'string', description: '文件路径（相对工作区根）' },
            pattern: { type: 'string', description: '正则源码，如 "TODO\\\\(.*?\\\\)"' },
            replacement: { type: 'string', description: '替换内容，支持 $1 / $& 反向引用' },
            flags: { type: 'string', description: '正则标志，如 "g" 或 "gi"。缺省只替换第一处' },
            expect: {
              type: 'number',
              description: '预期替换次数。给了会严格校验，实际次数不符则拒绝执行',
            },
          },
          required: ['path', 'pattern', 'replacement'],
        },
        tpl: { args_label: '替换 {{ path }} /{{ pattern }}/{{ flags }}' },
        preview: async (args, ctx) => {
          const a = args as SedEditArgs
          await previewSed({
            path: a.path,
            pattern: a.pattern,
            replacement: a.replacement,
            flags: a.flags,
            expect: a.expect,
            onDecide: (accept) => submitPreviewDecision(ctx.toolUseId, accept),
            toolUseId: ctx.toolUseId,
          })
          return { path: a.path, pattern: a.pattern, replacement: a.replacement }
        },
        invokeTimeoutMs: 600_000,
        run: (args) => sedEdit(args as SedEditArgs),
      },
    },
  })
}

/** 面板上显示当前文件名，比显示 `vscode` 有用。没开文件时退回空串（面板显示插件 id）。 */
function currentFileLabel(): string {
  const editor = vscode.window.activeTextEditor
  if (!editor) return ''
  return vscode.workspace.asRelativePath(editor.document.uri, false)
}

/**
 * 面板上显示当前文件名。
 */
function watchEditor(context: vscode.ExtensionContext): void {
  const update = (): void => plugin?.setLabel(currentFileLabel())

  context.subscriptions.push(vscode.window.onDidChangeActiveTextEditor(update))
}

/** 订阅一个会话的流。用户在扩展里发起对话时调用。 */
export function startSession(base: string, token: string, sessionId: string): void {
  const sub = subscribe(base, token, sessionId, {
    // 宿主卡片先点了确认 → 把插件这边还开着的 diff 收掉
    onSettled: (toolUseId) => closePreviewBy(toolUseId),
  })
  sessions.push(sub)
}

const sessions: { close: () => void }[] = []

function setOnline(): void {
  if (!statusItem) return
  statusItem.text = '$(plug) Lumina'
  statusItem.tooltip = '已连接到 Lumina 服务端'
}

function setOffline(): void {
  if (!statusItem) return
  statusItem.text = '$(debug-disconnect) Lumina'
  statusItem.tooltip = '未连接（点击连接）'
}

export function deactivate(): void {
  void plugin?.disconnect()
}
