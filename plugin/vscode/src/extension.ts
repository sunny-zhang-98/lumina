import * as vscode from 'vscode'
import { definePlugin, type Plugin } from '@agent/plugin-sdk'
import { nodeWebSocket } from './ws-shim'
import { STATE, readSelection, readWorkspace } from './state'
import { runCommand, type RunCommandArgs } from './command'
import {
  acceptPreview,
  applyEdit,
  registerCloseWatcher,
  registerPreviewProvider,
  rejectPreview,
  type EditFileArgs,
} from './edit'
import { AsyncQueue, handleApprovals, subscribe } from './stream'
import {
  appendFile,
  createFile,
  deleteFile,
  openFile,
  sedEdit,
  type AppendFileArgs,
  type CreateFileArgs,
  type DeleteFileArgs,
  type OpenFileArgs,
  type SedEditArgs,
} from './files'
import type { ApprovalRequest } from './approval'

/**
 * VSCode 侧的统一插件身份。
 *
 * 工具与状态都注册在这一个 `plugin_id` 下 —— 实例（窗口）由 WS 连接区分，
 * 不在这里体现。
 */
export const PLUGIN_ID = 'vscode'

/** 状态栏：让用户随时看到是否连上。 */
let statusItem: vscode.StatusBarItem | undefined
let plugin: Plugin | undefined

export function activate(context: vscode.ExtensionContext): void {
  statusItem = vscode.window.createStatusBarItem(vscode.StatusBarAlignment.Right, 100)
  statusItem.command = 'agent.connect'
  setOffline()
  statusItem.show()

  context.subscriptions.push(
    statusItem,
    vscode.commands.registerCommand('agent.setToken', () => setToken(context)),
    vscode.commands.registerCommand('agent.connect', () => connect(context)),
    vscode.commands.registerCommand('agent.disconnect', () => disconnect()),
    vscode.commands.registerCommand('agent.acceptPreview', () => acceptPreview()),
    vscode.commands.registerCommand('agent.rejectPreview', () => rejectPreview()),
  )

  watchEditor(context)
  registerPreviewProvider(context)
  registerCloseWatcher(context)
  void connect(context)
}

/** 输入框里配令牌。存进 secrets —— 不落 settings.json、不进 git、不参与 Settings Sync。 */
async function setToken(context: vscode.ExtensionContext): Promise<void> {
  const input = await vscode.window.showInputBox({
    title: 'Agent 插件令牌',
    prompt: '服务端的 PLUGIN_REGISTER_TOKEN。留空则清除已保存的令牌',
    password: true,
    ignoreFocusOut: true,
  })
  // 用户按 Esc 取消 → undefined，什么都不改
  if (input === undefined) return

  if (input === '') {
    await context.secrets.delete('agent.token')
    vscode.window.showInformationMessage('已清除令牌')
  } else {
    await context.secrets.store('agent.token', input)
    vscode.window.showInformationMessage('令牌已保存，正在重新连接…')
  }
  void connect(context)
}

function connect(context: vscode.ExtensionContext): void {
  // 令牌只从 secrets 读：它是凭据，不该出现在可被提交的 settings.json 里
  void (async () => {
    const token = await context.secrets.get('agent.token')
    if (!token) {
      vscode.window.showWarningMessage('没有配置 agent.token，无法连接')
      return
    }

    await plugin?.disconnect()
    plugin = createPlugin()
    plugin.on('status', ({ status }: { status: string }) => {
      if (status === 'online') setOnline()
      else if (status === 'offline') setOffline()
    })

    const base = vscode.workspace.getConfiguration('agent').get<string>('url', 'ws://localhost:3000')

    // 审批通道：SSE 收到请求 → 编辑器弹窗 → 回传决定
    startApprovalLoop(base, token, context)

    plugin.connect({
      url: `${base.replace(/\/$/, '')}/api/plugin-ws`,
      token,
      // VSCode 扩展宿主是 Node，用 ws + 适配层，而不是浏览器 WebSocket
      socketFactory: (url) => nodeWebSocket(url),
    })
  })()
}

async function disconnect(): Promise<void> {
  await plugin?.disconnect()
  plugin = undefined
  setOffline()
}

/**
 * 插件定义。
 *
 * 状态在阶段 2 接入；工具在阶段 3、4 接入。
 */
function createPlugin(): Plugin {
  return definePlugin({
    id: PLUGIN_ID,
    label: currentFileLabel(),
    version: '0.1.0',
    tools: {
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
        paramsText: '$ {{ command }}',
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
            file: { type: 'string', description: 'workspace 相对路径，如 src/main.ts' },
            old_string: {
              type: 'string',
              description: '要被替换的原文，必须与文件内容完全一致且唯一出现；空串 = 在文件开头插入',
            },
            new_string: { type: 'string', description: '替换成的内容。空串 = 删除' },
          },
          required: ['file', 'old_string', 'new_string'],
        },
        paramsText: '编辑 {{ file }}',
        // 插件自审：确认在 run() 内部（开 diff + 标题栏按钮）完成，宿主直接 invoke
        approval: 'plugin',
        // 用户可能看 10 分钟才点按钮，宿主别提前掐断（与插件内部 timer 对齐）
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
        paramsText: '打开 {{ path }}{% if line %}:{{ line }}{% endif %}',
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
        paramsText: '新建 {{ path }}',
        approval: 'plugin',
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
        paramsText: '删除 {{ path }}',
        approval: 'plugin',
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
        paramsText: '追加 {{ path }}',
        approval: 'plugin',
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
        paramsText: '替换 {{ path }} /{{ pattern }}/{{ flags }}',
        approval: 'plugin',
        invokeTimeoutMs: 600_000,
        run: (args) => sedEdit(args as SedEditArgs),
      },
    },
    states: {
      [STATE.selection]: {
        chineseName: '当前选区',
        description:
          '用户此刻在编辑器里打开的文件、光标所在的行列，以及选中文本（若有）。' +
          '行号是 0-based。用户说「这里」「这个函数」时指的就是它。',
        schema: { type: 'object' },
        get: readSelection,
      },
      [STATE.workspace]: {
        chineseName: '工作区',
        description: '当前打开的文件夹根目录。执行命令时的工作目录、以及文件相对路径都相对它。',
        schema: { type: 'object' },
        get: readWorkspace,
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
 * 把编辑器里的变化推上去。
 *
 * 推的是**兜底快照**：系统每轮会先 `state.get` 现取，取不到才用这个。所以这里不是
 * 数据通路，只是让冷启动/超时的时候面板不至于空着 —— 节流由 SDK 负责（100ms）。
 */
function watchEditor(context: vscode.ExtensionContext): void {
  const push = (): void => {
    plugin?.setLabel(currentFileLabel())
    plugin?.pushState({
      [STATE.selection]: readSelection() ?? null,
      [STATE.workspace]: readWorkspace(),
    })
  }

  context.subscriptions.push(
    vscode.window.onDidChangeActiveTextEditor(push),
    vscode.window.onDidChangeTextEditorSelection(push),
  )
}

/**
 * 审批通道的长期循环。
 *
 * 队列串行化：一次只弹一个模态框。SSE 流的重连不在这一层 —— 会话由用户在扩展里
 * 发起，流由 [`startSession`] 建立，这里只负责把请求变成弹窗。
 */
function startApprovalLoop(
  base: string,
  token: string,
  context: vscode.ExtensionContext,
): void {
  const queue = new AsyncQueue<ApprovalRequest>()
  void handleApprovals(base, token, queue)
  approvalQueue = queue

  context.subscriptions.push({ dispose: () => (approvalQueue = undefined) })
}

/** 当前会话的审批队列。没有会话时为 undefined，审批请求无处可去。 */
let approvalQueue: AsyncQueue<ApprovalRequest> | undefined

/** 订阅一个会话的流。用户在扩展里发起对话时调用。 */
export function startSession(base: string, token: string, sessionId: string): void {
  const sub = subscribe(base, token, sessionId, {
    onApproval: (req) => approvalQueue?.push(req),
  })
  sessions.push(sub)
}

const sessions: { close: () => void }[] = []

function setOnline(): void {  if (!statusItem) return
  statusItem.text = '$(plug) Agent'
  statusItem.tooltip = '已连接到 Agent 服务端'
}

function setOffline(): void {
  if (!statusItem) return
  statusItem.text = '$(debug-disconnect) Agent'
  statusItem.tooltip = '未连接（点击连接）'
}

export function deactivate(): void {
  void plugin?.disconnect()
}
