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
        run: (args) => runCommand(args as RunCommandArgs),
      },
      apply_edit: {
        chineseName: '修改文件',
        group: '工作区.编辑',
        description:
          '修改工作区里的一个文件：把 `old` 换成 `new`。`old` 必须与文件内容完全一致、' +
          '且在文件里唯一出现（空串 = 插到文件开头），`new` 为空串表示删除。' +
          '一次只改一处，改多处请多次调用。先读文件再照抄原文，别凭记忆写。' +
          '会先在 VSCode 里打开 diff 供用户确认，确认后才落盘。',
        parameters: {
          type: 'object',
          properties: {
            file: { type: 'string', description: 'workspace 相对路径，如 src/main.ts' },
            old: {
              type: 'string',
              description: '要被替换的原文，必须与文件内容完全一致且唯一出现；空串 = 在文件开头插入',
            },
            new: { type: 'string', description: '替换成的内容。空串 = 删除' },
          },
          required: ['file', 'old', 'new'],
        },
        // 插件自审：确认在 run() 内部（开 diff + 标题栏按钮）完成，宿主直接 invoke
        approval: 'plugin',
        // 用户可能看 10 分钟才点按钮，宿主别提前掐断（与插件内部 timer 对齐）
        invokeTimeoutMs: 600_000,
        run: (args) => applyEdit(args as EditFileArgs),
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
