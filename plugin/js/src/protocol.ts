/**
 * 协议 v2 的线上类型 —— Rust 侧 `src/plugins/protocol.rs` 的镜像。
 *
 * 全项目只有这一处定义线上形状，其余模块只引用它，不再各自拼 JSON 字面量。
 * 这样最容易出的那类错（字段名拼错、该带的可选字段没带）会被类型系统在地面拦住，
 * 而不是等到服务端回一个 `INVALID_PARAMS`。
 *
 * # 三种帧共用一个信封
 *
 * ```text
 * 请求     { id, method, params }        —— 需要应答
 * 响应     { id, result } | { id, error } —— 带回对方的 id，**不带 method**
 * 通知     { method, params }            —— 不应答
 * ```
 *
 * 响应帧没有 `method`，所以只能靠 `id` 找回等待中的请求 —— 这也是
 * [`classify`] 判别的全部依据。
 *
 * `id` 只在自己这个方向上唯一：插件侧用 `c-1`、`c-2`…，系统侧用 `s-`。
 * 两个方向的 id 空间互不相干，撞了也没关系。
 */

export const PROTOCOL_VERSION = '2'

/** 协议层失败。**与业务失败不是一回事** —— 见 [`InvokeResult`]。 */
export interface ProtocolError {
  code: string
  message: string
}

// ── 帧 ────────────────────────────────────────────────────────────────────

export interface RequestFrame {
  id: string
  method: string
  params?: unknown
}

export interface ResponseFrame {
  id: string
  result?: unknown
  error?: ProtocolError
}

export interface NotificationFrame {
  method: string
  params?: unknown
}

export type IncomingFrame = RequestFrame | ResponseFrame | NotificationFrame

export type FrameKind = 'request' | 'response' | 'notification'

/**
 * 判别一帧属于哪一类。
 *
 * 依据只有「有没有 `id`」和「有没有 `method`」两条 —— 与 Rust 侧那个 untagged
 * 枚举的判别方式保持一致。字段缺失、类型不对时不抛异常，一律当通知（最无害的
 * 那一类：不应答、不配对）。
 */
export function classify(frame: unknown): FrameKind {
  if (typeof frame !== 'object' || frame === null) return 'notification'
  const f = frame as Record<string, unknown>
  if (typeof f.id !== 'string') return 'notification'
  return typeof f.method === 'string' ? 'request' : 'response'
}

// ── 方法名 ────────────────────────────────────────────────────────────────
//
// 放常量里而不是散落的字符串字面量：两侧对不上时是**静默**失败
// （服务端回 UNKNOWN_METHOD，而插件那边看起来只是「没反应」）。

export const method = {
  HELLO: 'hello',
  REGISTER: 'register',
  BYE: 'bye',
  STATE_UPDATE: 'state.update',
  INSTANCE_UPDATE: 'instance.update',
  INVOKE: 'invoke',
  STATE_GET: 'state.get',
  PREVIEW: 'preview',
} as const

/** 关闭码。与服务端 `proto::close_code` 一一对应。 */
export const closeCode = {
  /** 正常关闭（插件主动下线） */
  NORMAL: 1000,
  /** 协议错误：版本不符、消息不合法、超出体积上限 */
  PROTOCOL_ERROR: 4400,
  /** 鉴权失败 */
  UNAUTHORIZED: 4401,
  /** `(plugin_id, instance_id)` 被同身份的新连接顶替 */
  REPLACED: 4409,
} as const

// ── hello ─────────────────────────────────────────────────────────────────

export interface HelloParams {
  protocol_version: string
  plugin_id: string
  instance_id: string
  /** 展示名，运行时可改（`instance.update`）。留空则服务端用 instance_id 显示 */
  label?: string
  version?: string
}

export interface HelloResult {
  ok: true
  plugin_id: string
  instance_id: string
}

// ── register ──────────────────────────────────────────────────────────────

/** 工具声明。`name` 是**局部名**（不带命名空间前缀），由 SDK 从对象键填。 */
export interface ToolPayload {
  name: string
  /** 给 LLM 看的一句话，决定模型会不会用、用得对不对 */
  description: string
  /** JSON Schema，原样成为 Anthropic 工具的 `input_schema` */
  parameters: Record<string, unknown>
  /**
   * 工具名里的命名空间前缀，缺省取 `plugin_id`。
   *
   * 存在的理由是**一条连接可以拥有多个命名空间**：一个本地环境客户端既要提供
   * `fs.*` 又要提供 `web.*`，而 `plugin_id` 只能有一个。命名空间只决定工具名，
   * `plugin_id` 才是连接、会话绑定和状态的键。
   */
  namespace?: string
  chinese_name?: string
  /**
   * 面板分组，形如 `"文本编辑.插入"`。空 = 未声明。
   *
   * **纯展示**：不进工具名、不进发给模型的请求。面板取第一段作标题，
   * 不声明时回落到命名空间。校验只防爆（段非空、无控制字符、≤64 字符）。
   */
  group?: string
  /** 沙箱里的参数视图模板，输入以 `window.__AGENT_DATA` 注入 */
  view_html?: string
  /**
   * 声明本工具支持 `preview`（执行前预览）。
   *
   * 只对需要审批（`auto_run: false`）的工具才有意义 —— 系统只对声明了它的工具
   * 发起 `preview` 调用。声明后必须实现对应的 `preview` 处理器。
   */
  preview?: boolean
  /**
   * 审批权归属，缺省 `'host'`。
   *
   * - `'host'`   → 宿主弹审批卡片，可先 `preview`
   * - `'plugin'` → 宿主直接 `invoke`，插件自己审；拒绝时 invoke 回 `ok: false`
   */
  approval?: 'host' | 'plugin'
  /**
   * 本工具 `invoke` 最长可以跑多久（毫秒），缺省 30000。
   * 审批在插件内部完成、要等用户点按钮的工具必须调大。
   */
  invoke_timeout_ms?: number
}

/** 状态声明。`key` 同样只是局部名，完整名是 `<plugin_id>.<key>`。 */
export interface StatePayload {
  key: string
  /** 给 LLM 看的 —— 决定模型能不能理解这个观察量意味着什么 */
  description: string
  /** 值的 JSON Schema；**只用于面板展示和排错**，系统不校验 */
  schema: Record<string, unknown>
  chinese_name?: string
  view_html?: string
}

export interface RegisterParams {
  tools: ToolPayload[]
  states: StatePayload[]
}

export interface RejectedItem {
  name: string
  reason: string
}

export interface RegisterResult {
  ok: true
  /** 完整名（`<plugin_id>.<局部名>`），工具与状态混在一起 */
  registered: string[]
  /** 单个不合法的条目。**不会**让整次注册失败 */
  rejected: RejectedItem[]
}

// ── invoke（系统 → 插件） ─────────────────────────────────────────────────

/**
 * 调用上下文。四个字段**总是**存在。
 *
 * 调用方不能指定实例 —— 目标实例由系统按会话绑定解析好填进来，插件只读不改。
 * 这也意味着插件可以用 `instance_id` 认自己、用 `session_id` 区分是哪个会话在调。
 */
export interface InvokeContext {
  session_id: string
  /** Anthropic 的工具调用 id，可当**幂等键**用（重试时同一个值） */
  tool_use_id: string
  plugin_id: string
  instance_id: string
}

export interface InvokeParams {
  /** **局部名**，不是 `<plugin_id>.<name>` 完整名 */
  tool: string
  input: Record<string, unknown>
  context: InvokeContext
  /** 单次调用的超时（毫秒），由系统给出 */
  timeout_ms: number
}

/** 富视图。`html` 是不可信内容，渲染方必须走沙箱 iframe。 */
export interface Render {
  kind: 'view'
  html: string
  data?: unknown
  /** 建议高度，服务端限制在 40–1200 */
  height?: number
}

/**
 * `invoke` 的应答。
 *
 * **`ok: false` 是业务失败，不是协议错误** —— 区别很重要：`error.message` 会被
 * 原样放进 LLM 的上下文，所以那句话要写得像给人看的（「当前文件是只读的」），
 * 而不是像给日志看的（"EACCES at fs.js:42"）。
 *
 * 两者都成功回到调用方，只是模型看到的措辞不同。
 */
export interface InvokeResult {
  ok: boolean
  /** 回给模型的文本。`null` 表示「做完了但没什么可说的」 */
  result?: string | null
  render?: Render
  error?: ProtocolError
}

// ── state.get（系统 → 插件） ──────────────────────────────────────────────

/**
 * 状态取值请求。
 *
 * 注意**没有 `session_id`**：状态是**实例级**的，不是会话级的。同一个实例被两个
 * 会话共用时，看到的状态是同一份。
 */
export interface StateGetParams {
  keys: string[]
}

export interface StateGetResult {
  ok: boolean
  /** 缺 key（或值为 null）= 「此刻没有值」，呈现时会标成「不可用」 */
  values: Record<string, unknown>
  error?: ProtocolError
}

// ── state.update / instance.update（插件 → 系统，通知） ───────────────────

export interface StateUpdateParams {
  /** **只放本次变化的 key**，系统按 key 覆盖合并。推 `null` 表示删掉该 key */
  values: Record<string, unknown>
}

export interface InstanceUpdateParams {
  /** `instance_id` 不变 —— 它是身份，`label` 只是显示 */
  label: string
}
