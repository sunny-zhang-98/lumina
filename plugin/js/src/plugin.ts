/**
 * 开发者面对的那一层：声明工具，然后 `connect()`。**完全不碰 WebSocket。**
 *
 * ```ts
 * const plugin = definePlugin({
 *   id: 'editor',
 *   tools: { insert_text: { description: '…', parameters: {…}, run: (args) => '…' } },
 * })
 * plugin.connect({ url: 'ws://localhost:2663/api/plugin-ws', token: '…' })
 * ```
 */

import { Connection, type ConnectionOptions, type ConnectionStatus } from './connection'
import { getInstanceId, rotateInstanceId } from './instance'
import {
  type HelloParams,
  type InvokeContext,
  type InvokeParams,
  type InvokeResult,
  type PreviewResult,
  type RegisterParams,
  type RegisterResult,
  type Render,
  type ToolTpl,
  method,
} from './protocol'

/**
 * 业务失败。
 *
 * 抛它 = 回一个 `ok: false`，`message` 会被**原样**放进 LLM 的上下文。所以把它
 * 写成模型看了能纠正自己的话（「当前文件是只读的，无法插入」），而不是给日志看的
 * 那种（"EACCES: permission denied, open '/a.ts'"）。
 *
 * `code` 会以 `[CODE] message` 的形式出现，便于模型分辨同类失败。
 */
export class ToolError extends Error {
  constructor(
    message: string,
    readonly code = '',
  ) {
    super(message)
    this.name = 'ToolError'
  }
}

/** 调用上下文，字段名是 JS 惯例的 camelCase（线上是 snake_case）。 */
export interface ToolContext {
  /** 哪个会话在调 */
  sessionId: string
  /** Anthropic 的工具调用 id。**可当幂等键用** —— 重试时是同一个值 */
  toolUseId: string
  pluginId: string
  /** 目标实例由系统按会话绑定解析好填进来。插件只读，改不了 */
  instanceId: string
}

/**
 * `run()` 的返回值。
 *
 * - 字符串 → 直接作为给模型的结果
 * - `null` / `undefined` → 「做完了，没什么可说的」
 * - `{ result, render }` → 带富视图（`render.html` 会被沙箱渲染）
 */
export type ToolReturn =
  | string
  | null
  | undefined
  | { result?: string | null; render?: Render }

export interface ToolDefinition<Args = Record<string, unknown>> {
  /** 给 LLM 看的一句话 —— 决定模型会不会用、用得对不对 */
  description: string
  /** JSON Schema，原样成为 Anthropic 工具的 `input_schema` */
  parameters?: Record<string, unknown>
  /**
   * 工具名里的命名空间前缀，缺省取 `plugin.id`。
   *
   * 一条连接可以拥有**多个**命名空间：一个本地环境客户端既要提供 `fs.*`
   * 又要提供 `web.*`，而 `plugin.id` 只能有一个。命名空间只决定工具名，
   * `plugin.id` 才是连接、会话绑定和状态的键。
   */
  namespace?: string
  chineseName?: string
  /**
   * 面板分组，形如 `"文本编辑.插入"`。空 = 未声明。
   *
   * **纯展示**：不进工具名、不进发给模型的请求、也不影响用户在角色里存的白名单。
   * 所以以后重新分组不必改工具名 —— 这正是它单独成一个字段的原因。
   * 面板取第一段作标题，不声明时回落到命名空间。
   */
  group?: string
  /**
   * 可选：**执行前预览**。这个方法的存在本身就是「本工具支持预览」的声明。   *
   * 系统只在需要审批（角色里 `auto_run: false`）时调用它，用来在确认卡片上渲染
   * 「假如执行会怎样」（典型用法：一个 diff）。**返回值就是预览数据**（任意 JSON），
   * 怎么渲染由 `tpl.preview` 决定；不声明模板则宿主按 JSON 展示。
   *
   * **必须无副作用。** 用户可能最终拒绝，也可能插件先离线、系统此后再也不调
   * `run()` —— 预览调用过而 `run()` 没来是正常情况。
   *
   * 算不出预览就 `throw` 或返回 `undefined`：系统一律当作「没有预览」，卡片退回
   * 显示原始参数，**审批完全不受影响**。
   */
  preview?: (args: Args, ctx: ToolContext) => unknown
  /** 渲染模板组（jinja2）。全部可选，没给的字段前端回落 JSON */
  tpl?: ToolTpl
  /**
   * 本工具 `invoke` / `preview` 的超时（毫秒），缺省 30000。
   * 审批要等用户点按钮的工具必须调大，否则宿主会提前判超时。
   */
  invokeTimeoutMs?: number
  run: (args: Args, ctx: ToolContext) => ToolReturn | Promise<ToolReturn>
}

export interface PluginConfig {
  /** `^[a-z0-9][a-z0-9-]*$`（禁 `.`、禁 `_`、禁大写）。`fs` / `web` 是**普通**命名空间 */
  id: string
  /** 展示名，运行时可改（`setLabel`） */
  label?: string
  /** 实例 id：不填则按标签页生成/持久化（浏览器）；VS Code 这类宿主用工作目录当 id */
  instanceId?: string
  version?: string
  tools?: Record<string, ToolDefinition<any>>
}

export interface ConnectOptions {
  /** 形如 `ws://localhost:3000/api/plugin-ws` */
  url: string
  /** `PLUGIN_REGISTER_TOKEN` */
  token?: string
  /** 关掉自动重连（默认开） */
  reconnect?: boolean
  /** 注入 WebSocket 实现，便于非浏览器环境或测试 */
  socketFactory?: ConnectionOptions['socketFactory']
  backoffBaseMs?: number
  backoffMaxMs?: number
}

export type PluginEvent = 'registered' | 'status' | 'error' | 'invoked' | 'approvalSettled'

type Listener = (payload: any) => void

const PLUGIN_ID_RE = /^[a-z0-9][a-z0-9-]*$/
const LOCAL_NAME_RE = /^[a-zA-Z0-9_-]+$/

export class Plugin {
  /** 本实例的 id。被顶替后会换一个新的（见 `connection.ts` 的 `onSuperseded`）。 */
  private instanceId: string
  private label: string
  private connection: Connection | null = null
  private readonly listeners = new Map<PluginEvent, Set<Listener>>()

  constructor(readonly config: PluginConfig) {
    validate(config)
    this.instanceId = config.instanceId ?? getInstanceId(config.id)
    this.label = config.label ?? ''
  }

  get id(): string {
    return this.config.id
  }

  /** 当前实例 id。 */
  get instance(): string {
    return this.instanceId
  }

  /** 握手完成、连接可用。 */
  get online(): boolean {
    return this.connection?.online ?? false
  }

  connect(options: ConnectOptions): void {
    if (this.connection) {
      // 重复 connect 不算错：先把旧的停掉，避免留下一条没人管的连接
      void this.connection.stop()
    }

    this.connection = new Connection({
      url: options.url,
      token: options.token,
      reconnect: options.reconnect,
      socketFactory: options.socketFactory,
      backoffBaseMs: options.backoffBaseMs,
      backoffMaxMs: options.backoffMaxMs,
      helloParams: () => this.helloParams(),
      registerParams: () => this.registerParams(),
      handleRequest: (name, params) => this.handleRequest(name, params),
      handleNotification: (name, params) => this.handleNotification(name, params),
      onSuperseded: () => {
        // 有别的连接拿着同样的 (id, instance_id) 连进来了 —— 通常是复制出来的
        // 标签页。换一个新 id，两边就各是各的实例了。
        // 显式给了 instanceId（VS Code 用工作目录）的宿主意在「稳定」，
        // 被顶替也**不该**换 —— 换掉就把身份丢了，下次又变一个人。
        if (!this.config.instanceId) {
          this.instanceId = rotateInstanceId(this.config.id)
        }
        console.warn(
          `[agent-plugin] 实例 \`${this.config.id}\` 被同身份的新连接顶替，` +
            `更新实例 id \`${this.instanceId}\` 重连`,
        )
      },
      onRegistered: (result) => this.onRegistered(result),
      onError: (error) => this.emit('error', error),
      onStatusChange: (status, reason) => this.emit('status', { status, reason }),
    })

    this.connection.start()
  }

  /** 主动下线：发 `bye`、关闭，并且不再重连。 */
  async disconnect(): Promise<void> {
    await this.connection?.stop()
    this.connection = null
  }

  /**
   * 改展示名（比如文件从 `a.ts` 改成了 `b.ts`）。
   *
   * 只是个显示名 —— `instance_id` 不变，系统那边的绑定、工具、勾选都不受影响。
   */
  setLabel(label: string): void {
    this.label = label
    if (this.connection?.online) {
      this.connection.notify(method.INSTANCE_UPDATE, { label })
    }
  }

  /**
   * 送一条**通知**给服务端（无响应）。连不上就丢掉，返回是否发出。
   *
   * 审批结果走这条：用户在插件自己的审批界面里点了按钮，就把决定送回去 ——
   * 这和宿主卡片上的「确认执行」走的是同一个 `submit_approval` 入口，先到先得。
   */
  send(method: string, params: unknown): boolean {
    return this.connection?.notify(method, params) ?? false
  }

  on(event: PluginEvent, listener: Listener): () => void {
    let set = this.listeners.get(event)
    if (!set) {
      set = new Set()
      this.listeners.set(event, set)
    }
    set.add(listener)
    return () => set!.delete(listener)
  }

  // ── 内部 ────────────────────────────────────────────────────────────────

  private emit(event: PluginEvent, payload: unknown): void {
    const set = this.listeners.get(event)
    if (!set) return
    for (const listener of set) {
      try {
        listener(payload)
      } catch {
        // 监听器自己炸了不该影响插件运行
      }
    }
  }

  private onRegistered(result: RegisterResult): void {
    this.emit('registered', result)
  }

  private helloParams(): HelloParams {
    return {
      protocol_version: '2',
      plugin_id: this.config.id,
      instance_id: this.instanceId,
      label: this.label || undefined,
      version: this.config.version || undefined,
    }
  }

  private registerParams(): RegisterParams {
    return {
      tools: Object.entries(this.config.tools ?? {}).map(([name, tool]) => ({
        name,
        description: tool.description,
        parameters: tool.parameters ?? { type: 'object', properties: {} },
        namespace: tool.namespace,
        chinese_name: tool.chineseName,
        group: tool.group,
        // 声明与实现同源：写了 `preview` 处理器就等于声明支持预览，不可能对不上
        preview: tool.preview ? true : undefined,
        tpl: tool.tpl,
        invoke_timeout_ms: tool.invokeTimeoutMs,
      })),
    }
  }

  private async handleRequest(name: string, params: unknown): Promise<unknown | undefined> {
    switch (name) {
      case method.INVOKE:
        return this.handleInvoke(params as InvokeParams)
      case method.PREVIEW:
        return this.handlePreview(params as InvokeParams)
      default:
        // 交给连接层回一个 UNKNOWN_METHOD，而不是静默丢弃
        return undefined
    }
  }

  /**
   * 系统发来的通知（无 `id`，不期待响应）。
   *
   * 目前只有 `tool.approval.settled` —— 审批已经有人决定了（比如用户先在宿主
   * 卡片上点了），插件把还开着的审批界面收起来。
   */
  private handleNotification(name: string, params: unknown): void {
    if (name === method.TOOL_APPROVAL_SETTLED) {
      this.emit('approvalSettled', params)
      return
    }
    this.emit('error', new Error(`收到未知的通知：${name}`))
  }

  private async handleInvoke(params: InvokeParams): Promise<InvokeResult> {
    const tool = this.config.tools?.[params?.tool]
    if (!tool) return unknownTool(this.config.id, params?.tool)

    const ctx = this.contextOf(params)
    this.emit('invoked', { tool: params.tool, input: params.input, ctx })

    try {
      return normalizeReturn(await tool.run(params.input ?? {}, ctx))
    } catch (e) {
      return failed(e)
    }
  }

  /**
   * 执行前预览。
   *
   * 与 `invoke` 共用一套归一化和错误处理，差别只有两处：没声明预览的工具**不会**
   * 被走到（系统只看 `preview: true` 才发），真走到了就说明声明和实现对不上；
   * 以及失败时**不抛**，照样回 `ok: false` —— 系统那边把它读作「没有预览」，
   * 卡片退回显示原始参数，审批不受影响。
   */
  private async handlePreview(params: InvokeParams): Promise<PreviewResult> {
    const tool = this.config.tools?.[params?.tool]
    // 没声明预览的工具不会被走到；真走到了或抛异常，一律回 `{}` —— 宿主读作
    // 「没有预览」，卡片退回显示原始参数，审批不受影响。
    if (!tool?.preview) return {}
    try {
      const data = await tool.preview(params.input ?? {}, this.contextOf(params))
      return data === undefined ? {} : { data }
    } catch {
      return {}
    }
  }

  private contextOf(params: InvokeParams): ToolContext {
    const wire = params?.context ?? ({} as InvokeContext)
    return {
      sessionId: wire.session_id ?? '',
      toolUseId: wire.tool_use_id ?? '',
      pluginId: wire.plugin_id ?? this.config.id,
      instanceId: wire.instance_id ?? this.instanceId,
    }
  }
}

export function definePlugin(config: PluginConfig): Plugin {
  return new Plugin(config)
}

/** 工具不存在时的应答。`invoke` 和 `preview` 共用一个形状。 */
function unknownTool(pluginId: string, tool: unknown): InvokeResult {
  return {
    ok: false,
    error: {
      code: 'UNKNOWN_TOOL',
      message: `插件 \`${pluginId}\` 没有名为 \`${tool}\` 的工具`,
    },
  }
}

/**
 * 处理器的异常 → `ok: false`。
 *
 * `ToolError` 的措辞会**原样**进模型上下文（`invoke`）或进卡片（`preview`），
 * 所以是给人看的那句话；其余异常只留在日志里，对外一律是 `PLUGIN_INTERNAL`。
 */
function failed(e: unknown): InvokeResult {
  if (e instanceof ToolError) {
    return { ok: false, error: { code: e.code, message: e.message } }
  }
  return { ok: false, error: { code: 'PLUGIN_INTERNAL', message: messageOf(e) } }
}

/** 把 `run()` 的返回值归一成 `invoke` 的应答。 */
function normalizeReturn(out: ToolReturn): InvokeResult {
  if (out === undefined || out === null) return { ok: true, result: null }
  if (typeof out === 'string') return { ok: true, result: out }

  if (typeof out === 'object') {
    const o = out as { result?: string | null; render?: Render }
    if ('result' in o || 'render' in o) {
      const normalized: InvokeResult = { ok: true, result: o.result ?? null }
      if (o.render) normalized.render = o.render
      return normalized
    }
    // 返回了一个不在约定里的对象。与其丢掉，不如 JSON 化交给模型 ——
    // 丢掉的后果是模型收到一句「成功，但没内容」，比给一坨字符串更糟。
    return { ok: true, result: JSON.stringify(out) }
  }

  return { ok: true, result: String(out) }
}

/**
 * 定义期就校验，而不是等 `register` 被服务端拒。
 *
 * 服务端确实会逐条回报 `rejected`（那是给「运行时才发现的问题」准备的），但拼错
 * 插件名或名字里带个点属于**写代码时的错**，应该在调用 `definePlugin` 的那一刻
 * 就炸掉，并指出是哪一个。
 */
function validate(config: PluginConfig): void {
  if (!PLUGIN_ID_RE.test(config.id)) {
    throw new Error(
      `插件 id \`${config.id}\` 不合法：须匹配 /^[a-z0-9][a-z0-9-]*$/` +
        '（小写字母、数字、连字符，不能有 `.` 或 `_`）',
    )
  }
  for (const name of Object.keys(config.tools ?? {})) {
    if (!LOCAL_NAME_RE.test(name)) {
      throw new Error(
        `工具名 \`${name}\` 不合法：须匹配 /^[a-zA-Z0-9_-]+$/（不能包含 \`.\`，` +
          '命名空间由插件 id 自动加上）',
      )
    }
  }
}

function messageOf(e: unknown): string {
  if (e instanceof Error) return e.message
  return String(e)
}
