// ── Types ────────────────────────────────────────────────────────────────────

export interface Message {
  id: string
  /**
   * `scene` = 场景分隔线（也是 prune 的分段边界）；
   * `mode` = 模式切换记录。
   *
   * 两者都**只做展示、不进 LLM 对话**（后端 `DISPLAY_ROLES`）。
   * 它们的区别是语义：切模式不改分段，开新段不切权限。
   */
  role: 'user' | 'assistant' | 'scene' | 'mode'
  content: ContentBlock[]
  timestamp: number
  /** 标记：keep / compress / summarize / exclude；null/undefined = 没标记。 */
  action?: MessageAction | null
  /** compress 压出来的摘要文本。 */
  compress_summary?: string | null
  /** summarize 生成的简写文本。 */
  summarize_text?: string | null
  /** 属于哪条分支；null/undefined = 根分支。 */
  branch?: string | null
  /**
   * 产生这条消息的流程节点 id（`switch_mode` 节点）。
   *
   * 存节点不存模式 id：同一个模式可能挂在多个节点上（前端编辑 / 后端编辑 /
   * 用例编辑），只有节点才区分得出「这一次在干什么」。
   */
  step_id?: string | null
}

/**
 * 工具渲染描述符。后端计算、随消息一并持久化，前端按 `kind` 分发渲染器。
 * 目前只有插件自定义视图一种；后续的内置 diff 视图会作为新的 kind 加入。
 */
export type ToolRender = {
  kind: 'view'
  /** 不可信 HTML，必须塞进沙箱 iframe 渲染 */
  html: string
  data?: unknown
  height?: number
}

/**
 * 一次 LLM 调用的 token 用量。字段名与上游 usage **同名** —— 从 provider 到
 * 面板中间没有改名这一步，也就没地方能把数字弄错。
 *
 * 口径（已对真实接口实测）：`input_tokens` 与 `cache_read_input_tokens`
 * **互斥**，后者不含在前者里。一次 250 token 的 prompt 首轮报
 * `input=250, cache_read=0`，命中缓存后报 `input=122, cache_read=128` ——
 * 合计恒为 250。所以总消耗是**四者相加**（见 [`totalTokens`]），
 * 漏掉缓存项会让长会话的总数显著偏低。
 */
export interface TokenUsage {
  input_tokens: number
  output_tokens: number
  cache_read_input_tokens: number
  cache_creation_input_tokens: number
}

export const EMPTY_USAGE: TokenUsage = {
  input_tokens: 0,
  output_tokens: 0,
  cache_read_input_tokens: 0,
  cache_creation_input_tokens: 0,
}

/** 一次调用的总消耗。缓存命中算进去 —— 它是真实送达并计费的 prompt 部分。 */
export function totalTokens(u: TokenUsage): number {
  return (
    u.input_tokens + u.output_tokens + u.cache_read_input_tokens + u.cache_creation_input_tokens
  )
}

/**
 * 工具结果里的一张图。
 *
 * 与用户发的图**同形**：只有 `asset_id`，字节在 `/api/assets/:id`。
 * 渲染直接用 [`assetUrl`]，两条路（用户图 / 工具图）共用同一套缓存与
 * 错误处理，不必为 `data:` URL 另写一套。
 */
export interface ToolResultImage {
  asset_id: string
  media_type: string
  w: number
  h: number
}

/**
 * 落库的工具结果 `content` 可能是字符串、也可能是块数组（工具返回了图片时）。
 * 这里把两种形状统一成 `{content, images}`。
 *
 * 块数组里的图片**只有 asset_id，没有图片数据** —— 图片本体在
 * `images/<asset_id>` 文件里，`images` 里这几项只是拿去 `assetUrl()` 取图的引用。
 * 库里出现 base64 会让每轮 `convert_messages` 都解析一遍几 MB 的 JSONB。
 *
 * 纯函数，实时流和读库两条路共用。
 */
export function splitToolResultContent(raw: unknown): {
  content: string
  images: ToolResultImage[]
} {
  if (typeof raw === 'string') return { content: raw, images: [] }
  if (!Array.isArray(raw)) return { content: '', images: [] }
  const texts: string[] = []
  const images: ToolResultImage[] = []
  for (const b of raw as Array<Record<string, unknown>>) {
    if (b?.type === 'text' && typeof b.text === 'string') texts.push(b.text)
    if (b?.type === 'image') {
      const assetId = typeof b.asset_id === 'string' ? b.asset_id : ''
      // 没有 id 的图块渲染不出来 —— 跳过，别产生一个永远加载失败的 <img>
      if (assetId) {
        images.push({
          asset_id: assetId,
          media_type: typeof b.media_type === 'string' ? b.media_type : 'image/png',
          w: typeof b.w === 'number' ? b.w : 0,
          h: typeof b.h === 'number' ? b.h : 0,
        })
      }
    }
  }
  return { content: texts.join('\n'), images }
}

export type ContentBlock =
  // `html` 是**预渲染**产物：文本一产生就渲染好存进来，展示层直接 `v-html`，
  // 不再每次重渲染去调 `renderMarkdown`。构造入口见 `textBlock`。
  | { type: 'text'; text: string; html: string }
  | { type: 'thinking'; thinking: string }
  | {
      type: 'tool_use'
      id: string
      name: string
      input: Record<string, unknown>
      /**
       * `running` 是**前端本地**状态：点了确认、请求已发出、结果还没回来。
       * 后端不存它（落库只有「待确认」和结果两种事实）。存在的理由是慢工具
       * 执行期间按钮得消失，否则用户能点第二下。
       */
      approvalStatus?: 'pending' | 'running' | 'approved' | 'denied'
      /**
       * 待审批时的**效果预览**，来自工具的 `preview` 调用。
       *
       * **会落库**：后端在算出预览后补写回承载它的 `tool_use` 块（键 `preview_render`），
       * 所以刷新 / 切会话时直接从历史读回，不必再问插件。实时流走 SSE 事件（键是驼峰），
       * 落库读回走 `messageShape`（键是蛇形、那里做映射）—— 两条路都产出**同一个**字段。
       * 少数旧数据（落库前存的）没有它，才由 [`fetchToolPreview`] 兜底补取。
       */
      previewRender?: ToolRender
      /** 预览的一行摘要 */
      previewSummary?: string
      /** 这次审批是「危险」升级来的（danger 策略命中），前端渲染红色警报。 */
      danger?: boolean
      /** 策略给出的原因（危险原因 / blacklist / whitelist 的 ask 原因）。 */
      policyNote?: string
    }
  | {
      type: 'tool_result'
      tool_use_id: string
      /**
       * 结果的**文字**视图。图上不了这里 —— 图在 `images`。
       *
       * 落库时带图的结果是个块数组，`messageShape` 会把它拆成
       * 「`content` = 文本块拼接」+「`images` = 图块」，所以全项目只有这一种形状。
       */
      content: string
      /**
       * 工具结果里附带的图片（`fs.read_image`）。
       *
       * 与用户发的图**同一形状**（只有 `asset_id`），渲染一律走 [`assetUrl`]。
       * 后端在落库前把图存进 asset 表，所以历史里的图刷新后仍在，且库里
       * 不会因 base64 而膨胀。
       */
      images?: ToolResultImage[]
      render?: ToolRender
      is_error?: boolean
      display_name?: string
    }
  /**
   * 用户发来的图片。**只存 id 不存数据** —— 后端落库的也是这样一份，
   * 真正的字节在 `/api/assets/:id`（见 `assetUrl`）。
   *
   * `w` / `h` 是落库时记下的原始尺寸，用于按面积估 token；
   * 同时让 `<img>` 能在图片加载完之前就占好位置，避免消息区跳动。
   */
  | { type: 'image'; asset_id: string; media_type: string; w: number; h: number }
  /**
   * 本轮被中断的标记。后端在落库时就写进 assistant 消息，所以刷新页面后
   * 它和「继续」按钮都还在 —— 这是**耐久**的提示，不是一闪而过的 toast。
   */
  | { type: 'truncated'; level: number; maxTokens: number; reason: 'max_tokens' | 'unknown' }
  /** 场景记录：流程走到 `scene` 节点时插的一条分隔标记。 */
  | { type: 'scene'; step_id: string; step_name: string }
  /**
   * 模式切换记录：流程走到 `switch_mode` 节点时插的一条。
   *
   * **只存 `mode_id`，不存模式名** —— 模式可以被事后改名，名字在展示时按
   * `mode_id` 去当前 SOP 的 `modes` 里现查（见 `MessageItem`）。
   */
  | { type: 'mode'; step_id: string; step_name: string; mode_id: string }

/**
 * `ContentBlock` 里的工具调用块。
 *
 * 单拎一个别名而不是到处写 `ContentBlock & { type: 'tool_use' }`：**交叉**出来的
 * 类型不会是联合成员的窄化结果，`Extract` 才是；而预览要读的 `previewRender`
 * 只存在于这一个成员上。
 */
export type ToolUseBlock = Extract<ContentBlock, { type: 'tool_use' }>

export interface ToolSetting {
  name: string
  auto_run: boolean
  /** 挂在这个工具上的策略 id（不分 kind，加载时按策略自身 kind 分 danger/blacklist/whitelist）。 */
  policy_ids?: string[]
}

export interface Role {
  id: string
  name: string
  system_prompt: string
  tools: ToolSetting[]
  default_model_id?: string | null
  /**
   * 角色默认勾选的状态，完整名 `<plugin_id>.<state_key>`。
   *
   * 与实例无关（类型级）：换个实例不会让勾选失效。会话可以覆盖它 ——
   * 见 [`SessionDetail.state_selection`]。
   */
  state_selection: string[]
  /** 角色默认的工作模式（放行策略）。会话可覆盖。 */
  default_mode_id?: string | null
  /** 是否下发四个元工具。关掉时模型只能直接调 `tools` 里勾上的工具。 */
  meta_tools?: boolean
  created_at: string
}

// ── SOP types ────────────────────────────────────────────────────────────────

/**
 * 列表里的一项 SOP。成功和失败用同一个形状，用 `ok` 区分 ——
 * 加载失败的也会出现在列表里（`errors` 非空），前端要滤掉，别让用户选中。
 *
 * SOP 是纯文件（`~/.lumina/sops/<name>/sop.yaml`），没有 id，
 * 「名字」就是它的身份：建会话时提交的 `sop_name` 就是这里的 `name`。
 */
export interface SopItem {
  name: string
  ok: boolean
  path: string
  title: string | null
  description: string | null
  version: string | null
  /** 节点数。加载失败时为 null。 */
  node_count: number | null
  /** 起点节点标题，拿来当副标题。 */
  entry_title: string | null
  /** 加载失败的原因，可能多条。成功时是空数组。 */
  errors: string[]
}

// ── Provider / Model types ───────────────────────────────────────────────────

export interface Provider {
  id: string
  label: string
  models: ModelInfo[]
}

export interface ModelInfo {
  id: string // 全局唯一 model_id，如 "deepseek:deepseek-chat"
  label: string
  /**
   * 是否接受图片输入。缺省（老配置 / 后端没标）= 不支持。
   *
   * 输入框据此置灰图片按钮；后端在起 run 时还有一层拦截，两处判据同源
   * （都来自 `providers.yaml` 的 `vision`）。
   */
  vision?: boolean
}

export async function fetchProviders(): Promise<Provider[]> {
  const resp = await fetch('/api/providers')
  if (!resp.ok) throw new Error(`Failed to fetch providers: ${resp.status}`)
  return resp.json()
}

/** 上下文视图的一条：这次真正喂给模型的内容。 */
export interface ContextEntry {
  /** 对应原消息 id；合成条目（简写 / 压缩）是它所在轮的锚点 id。 */
  id: string
  kind: 'original' | 'summarize' | 'compress'
  /** `original` 时为空字符串。 */
  text: string
}

export interface SessionInfo {
  id: string
  title: string
  created_at: string
  updated_at: string
  /** 绑定的 SOP 名。`null` = 纯对话会话，没有流程。 */
  sop_name?: string | null
  /** 绑定 SOP 的 `title`（文件里的正经名字）；SOP 已删或加载失败时为 null。 */
  sop_title?: string | null
  /** 当前看哪条分支；null = 根分支。 */
  active_branch_id: string | null
  /** 窗口起点：这一轮（1-based）及更早的整轮排除；0 = 不排除。 */
  win_from: number
  /** 简写终点：起点之后到这一轮（含）简写；再往后保留原文。 */
  win_summarize: number
  /** 分支数。根分支算 1，即 1 + 真分叉数。 */
  branch_count: number
  /** 会话总 token 消耗（输入+输出+缓存四项之和）。0 = 没拿到 usage。 */
  total_tokens: number
}

/** 会话级实时开关的当前值（内存态，重启回默认）。 */
export interface SessionLive {
  thinking: boolean
  model_id: string | null
  /** 当前工作模式。`null` = 没配，元工具间接调用一律不放行。 */
  mode_id: string | null
  /**
   * 本会话的工作目录。`null` = 没设 → **本机工具（`fs.*` / `fs.run_command`）
   * 全部不可用**，模型调用它们会收到 `NO_WORKSPACE`。
   *
   * 存的是用户原样输入的路径，不是 canonicalize 之后的值 ——
   * 目录可能是符号链接，改了指向下次就跟着变。
   */
  workspace_root: string | null
}

export interface SessionDetail {
  session: SessionInfo
  messages: DbMessage[]
  /**
   * 「这次到底喂了什么」的上下文视图。`kind === 'original'` 的条目对应
   * `messages` 里的一条原消息；`summarize` / `compress` 是后端合成的文本
   * （`id` 是它所在轮的锚点），前端渲染成一条只读卡片。
   */
  context_messages: ContextEntry[]
  /**
   * 会话级的状态勾选覆盖。**`null` 与 `[]` 意思相反，别合并**：
   * `null` = 还没覆盖，跟随角色默认；`[]` = 明确一个都不要。
   * 界面必须把这两者显示得不一样，否则用户取消光所有勾选后，
   * 看到的东西和「角色默认本来就是空」一模一样，无从判断为什么没注入。
   */
  state_selection: string[] | null
  /**
   * 本会话**明确写过**的实例绑定：`plugin_id` → `instance_id`。
   *
   * 只含写过的，不含系统自动解析出来的 —— 「恰好一个实例在线」时
   * `resolve` 会自动用它，但那是运行时行为，不一定出现在这里。
   * 所以判断「这个插件要不要用户选」得看 `instances.length`，不能看这个表。
   */
  plugin_bindings: Record<string, string>
  /**
   * 会话级信任度档位。`null` = 用户没表过态，跟随后端默认档 ——
   * 与 `state_selection` 同一个道理，别用 `?? 3` 之外的方式抹平。
   */
  trust_level: number | null
  /** 实时开关当前值，刷新页面后用它恢复界面状态 */
  live: SessionLive
}

/** 一个信任度档位。数值全部来自后端，前端不复刻这张表（复刻必然漂移）。 */
export interface TrustSpec {
  level: number
  label: string
  emoji: string
  budget_tokens: number
  max_tokens: number
}

/**
 * 拉取档位表。前端只用它渲染中文名和 tooltip 里的真实 token 数，
 * **判档逻辑一律在后端**（`trust::resolve`），这里不做任何数值推导。
 */
export async function fetchTrustLevels(): Promise<{
  default_level: number
  levels: TrustSpec[]
}> {
  const resp = await fetch('/api/trust-levels')
  if (!resp.ok) throw await errorFrom(resp, 'Failed to fetch trust levels')
  return resp.json()
}

/**
 * 设置会话级信任度。`level` 传 `null` = 恢复默认档。
 *
 * 只影响**下一次**对话：本轮的上限在开流时就已经定死了。
 */
export async function setTrustLevel(
  sessionId: string,
  level: number | null,
): Promise<{ ok: boolean; trust_level: number | null }> {
  const resp = await fetch(`/api/sessions/${sessionId}/trust-level`, {
    method: 'PUT',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ level }),
  })
  if (!resp.ok) throw await errorFrom(resp, 'Failed to set trust level')
  return resp.json()
}

/**
 * 改会话级实时开关，**改完立即生效**：
 * - mode_id / thinking / model_id 都在**下一次 LLM call** 生效
 *
 * 只传要改的字段，没传的保持原值。
 *
 * **没有 role_id**：角色即流，进了会话就定死，中途只能切工作模式。
 */
export async function setSessionLive(
  sessionId: string,
  patch: Partial<SessionLive>,
): Promise<SessionLive & { ok: boolean }> {
  const resp = await fetch(`/api/sessions/${sessionId}/live`, {
    method: 'PATCH',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify(patch),
  })
  if (!resp.ok) throw await errorFrom(resp, 'Failed to set session live')
  return resp.json()
}

/**
 * 数据库里的一行消息。**不是** UI 的形状 —— 见 [`toUiMessages`](@/utils/messageShape)。
 *
 * 两处差异：`role='user'` 的行可能是工具的返回（Anthropic API 要求 tool_result
 * 跟在 user turn 里回来），以及 `tool_use.name` 存的是 API 名（下划线）而非内部名。
 */
export interface DbMessage {
  id: string
  session_id: string
  role: string
  content: ContentBlock[]
  /** 产生这条消息的流程节点 id；null = 用户手打的消息。 */
  step_id: string | null
  created_at: string
  /**
   * 生成本条 assistant 消息那次调用的用量。其余 role 恒为 0。
   *
   * 声明成可选并处处 `?? 0`：这是加载历史时唯一能重建「本会话累计消耗」的来源
   * （见 `ChatView` 的 `handleSelectSession`），一个 `undefined` 漏进去就会
   * 让合计变成 NaN，比少显示几个数字糟得多。
   */
  input_tokens?: number
  output_tokens?: number
  cache_read_input_tokens?: number
  cache_creation_input_tokens?: number
  /** 标记：keep / compress / summarize / exclude；null = 没标记。 */
  action?: MessageAction | null
  /** compress 压出来的摘要文本。 */
  compress_summary?: string | null
  /** summarize 生成的简写文本。 */
  summarize_text?: string | null
  /** 属于哪条分支；null = 根分支。 */
  branch?: string | null
}

/**
 * 工具对「假如执行会怎样」的回答。`render` 是要塞进沙箱 iframe 的视图，
 * `summary` 是一行文字。
 *
 * 空对象 = 「没有预览」，**不是错误** —— 工具没声明预览、插件离线、算不出来，
 * 对界面都是同一件事：卡片退回显示原始参数。所以调用方不必区分。
 */
export interface ToolPreview {
  /** 沙箱视图。空 = 只有摘要或什么都没有 */
  render?: ToolRender
  /** 一行摘要 */
  summary?: string
}

/**
 * 重新问一次工具预览。
 *
 * 预览不落库（工具历史里只有原始参数），所以刷新页面后卡片上那块效果得重新取 ——
 * 这是**唯一**的补齐机制。失败一律静默：补不上就显示参数，审批照样能走。
 */
export async function fetchToolPreview(
  sessionId: string,
  toolUseId: string,
): Promise<ToolPreview> {
  const params = new URLSearchParams({ session_id: sessionId, tool_use_id: toolUseId })
  try {
    const resp = await fetch(`/api/preview?${params.toString()}`)
    if (!resp.ok) return {}
    return await resp.json()
  } catch {
    return {}
  }
}

/** 插件实例的上线 / 离线 / 改名。`label` 只有 online 与 renamed 才有。 */
export interface PluginStatusEvent {
  kind: 'online' | 'offline' | 'renamed'
  plugin_id: string
  instance_id: string
  label?: string
}

export interface WsEvent {
  type:
    | 'session'
    | 'message_start'
    | 'thinking'
    | 'text_delta'
    | 'tool_call'
    | 'tool_result'
    | 'tool_approval_required'
    | 'plugin_status'
    | 'truncated'
    | 'usage'
    | 'done'
    | 'error'
  session_id?: string
  message_id?: string
  thinking?: string
  text?: string
  id?: string
  name?: string
  input?: Record<string, unknown>
  tool_use_id?: string
  content?: string
  /** 只有 `tool_result` 有。结果附带的图片（`fs.read_image`），空/缺省 = 纯文本结果。 */
  images?: ToolResultImage[]
  message?: string
  render?: ToolRender
  /** 只有 `tool_result` 有。工具未成功执行（被拒 / 中断）时为 true。 */
  is_error?: boolean
  /** 只有 `tool_result` 有。元工具真正调用的内层工具名（带 `↳ ` 前缀）。 */
  display_name?: string
  /** 只有 `tool_approval_required` 有。预览的一行摘要 */
  summary?: string
  /** 只有 `tool_approval_required` 有。策略给出的原因（危险 / ask 原因） */
  policy_note?: string
  /** 只有 `tool_approval_required` 有。是否危险升级的审批 */
  danger?: boolean
  /** 只有 `plugin_status` 有。嵌一层是后端故意的，别摊平（见后端 `SseEvent` 的注释） */
  event?: PluginStatusEvent
  /** 只有 `truncated` 有 */
  level?: number
  max_tokens?: number
  reason?: string
  /** 只有 `usage` 有。一次调用的增量，前端自行累加 */
  input_tokens?: number
  output_tokens?: number
  cache_read_input_tokens?: number
  cache_creation_input_tokens?: number
}

// ── Roles API ────────────────────────────────────────────────────────────────

/** 工具参数 JSON Schema 里的单个字段。只声明用得上的几个键，其余原样透传。 */
export interface ToolParam {
  type?: string | string[]
  description?: string
  enum?: unknown[]
  /** `type: "array"` 时的元素类型 */
  items?: { type?: string }
}

/** 工具参数的 JSON Schema。即发给 LLM 的那份 `parameters`。 */
export interface ToolSchema {
  type?: string
  properties?: Record<string, ToolParam>
  required?: string[]
}

export interface ToolDef {
  /** 内部名，形如 `fs.read_file`。工具的身份，`roles.tools` 里存的也是它。 */
  name: string
  /**
   * 同一工具在 LLM 侧的称呼，形如 `fs_read_file`（点号换成下划线）——
   * 模型不接受 `a.b` 形式的名字。
   *
   * 落库的 `tool_use` 块里存的是**这个**，所以重建历史时要靠它把名字翻回
   * `name`。别反向还原（把 `_` 换回 `.`）：`gitlab.create_issue` →
   * `gitlab_create_issue`，那样会拼成 `gitlab.create.issue`。
   * 映射是单射的，后端注册期有 `ApiNameConflict` 兜底。
   */
  api_name: string
  chinese_name: string
  /**
   * **发给 LLM 的工具描述**，不是人向文案。
   *
   * 它按「第一句说是什么，后面说参数语义」写，长度无界 —— 所以列表卡片只
   * clamp 两行，完整内容走详情视图（见 `ToolPickerModal`）。
   */
  description: string
  /**
   * 参数的 JSON Schema。后端一直在传，列表态没用上，详情视图拿它铺参数表。
   */
  parameters?: ToolSchema
  params_html: string
  /**
   * 工具卡**收起**时的单行纯文本模板，插值语法同 `params_html`。
   * 纯文本展示（Vue 自动转义），不走 `v-html`。空串 = 没有，前端只显示工具名。
   */
  params_text: string
  result_html: string
  /**
   * **仅供面板分组**，形如 `"文件.读取"`。空串 = 未声明。
   *
   * 它不参与工具身份 —— 工具名叫什么就是 `<plugin_id>.<局部名>`，与这里无关。
   * 所以重新分组不必改名，`roles.tools` 里存的白名单永远不会因此失效。
   * 面板取第一段作标题；空的时候回落到命名空间（见 `ToolPickerModal`）。
   */
  group: string
  /** 插件提供的**参数**视图模板，渲染于沙箱 iframe（内置工具为空） */
  view_html?: string | null
  source?: 'builtin' | 'plugin' | 'lua'
  plugin_id?: string | null
}

export async function fetchTools(): Promise<ToolDef[]> {
  const resp = await fetch('/api/tools')
  if (!resp.ok) throw new Error(`Failed to fetch tools: ${resp.status}`)
  return resp.json()
}

// ── Plugins API ──────────────────────────────────────────────────────────────

/** 插件的一个在线实例。一个插件可以有多个（如两个编辑器标签页）。 */
export interface PluginInstance {
  instance_id: string
  /** 展示名，插件可用 `instance.update` 改（如文件名 a.ts → b.ts） */
  label: string
  /** 插件通过 `state.update` 推来的快照值。兜底值，不是权威值 */
  state_values: Record<string, unknown>
}

export interface PluginInfo {
  plugin_id: string
  /** 最后一次接入时自报的版本 */
  version: string
  protocol_version: string
  /** 是否至少有一个实例连着。v2 里「在线」就是「有一条活连接」 */
  online: boolean
  instances: PluginInstance[]
  /** 工具与状态的**局部名** */
  tools: string[]
  states: PluginStateDef[]
  tool_count: number
  /** 上次见到它的时间；从没连上过时为 null */
  last_seen_at: string | null
}

/** 插件声明的状态。值是每轮注入上下文的观察量，不是可调用的工具。 */
export interface PluginStateDef {
  key: string
  chinese_name: string
  description: string
  schema: Record<string, unknown>
  view_html: string | null
}

/**
 * 拉插件列表。带上 `sessionId` 时，后端会顺路回一份该会话的**实例绑定** ——
 * 面板本来就在轮询这个端点，绑定跟着列表一起回来就不必另开通道同步。
 *
 * 不带 `sessionId`（还没有会话）时只拿到列表，`bindings` 为空对象。
 */
export async function fetchPlugins(
  sessionId?: string | null,
): Promise<{ plugins: PluginInfo[]; bindings: Record<string, string> }> {
  const query = sessionId ? `?session_id=${encodeURIComponent(sessionId)}` : ''
  const resp = await fetch(`/api/plugins${query}`)
  if (!resp.ok) throw new Error(`Failed to fetch plugins: ${resp.status}`)
  const data = await resp.json()
  return { plugins: data.plugins ?? [], bindings: data.bindings ?? {} }
}

/**
 * 全部 SOP，失败的也在里面（用 `ok` 区分）。
 *
 * 选 SOP 建会话的地方应该用 `fetchUsableSops()`，别直接用它。
 */
export async function fetchSops(): Promise<SopItem[]> {
  const resp = await fetch('/api/sops')
  if (!resp.ok) throw new Error(`Failed to fetch SOPs: ${resp.status}`)
  return resp.json()
}

/** 只留能加载的 SOP。加载失败的不该出现在「选一个开始对话」里。 */
export async function fetchUsableSops(): Promise<SopItem[]> {
  const all = await fetchSops()
  return all.filter(s => s.ok)
}

export async function fetchRoles(): Promise<Role[]> {
  const resp = await fetch('/api/roles')
  if (!resp.ok) throw new Error(`Failed to fetch roles: ${resp.status}`)
  return resp.json()
}

export async function createRole(data: {
  name: string
  system_prompt: string
  tools: ToolSetting[]
  default_model_id?: string
  state_selection?: string[]
  default_mode_id?: string | null
  meta_tools?: boolean
}): Promise<Role> {
  const resp = await fetch('/api/roles', {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify(data),
  })
  if (!resp.ok) throw new Error(`Failed to create role: ${resp.status}`)
  return resp.json()
}

export async function updateRole(
  id: string,
  data: {
    system_prompt?: string
    tools?: ToolSetting[]
    default_model_id?: string | null
    /** 角色默认的状态勾选。**只有 `string[]`**，没有 `null` —— 角色这一层没有「跟随」 */
    state_selection?: string[]
    /** 默认工作模式。`null` = 清空（间接调用一律拒绝）；字段缺省 = 不改。 */
    default_mode_id?: string | null
    /** 元工具开关。字段缺省 = 不改。 */
    meta_tools?: boolean
  },
): Promise<Role> {
  const resp = await fetch(`/api/roles/${id}`, {
    method: 'PUT',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify(data),
  })
  if (!resp.ok) throw new Error(`Failed to update role: ${resp.status}`)
  return resp.json()
}

export async function deleteRole(id: string): Promise<void> {
  const resp = await fetch(`/api/roles/${id}`, { method: 'DELETE' })
  if (!resp.ok) throw new Error(`Failed to delete role: ${resp.status}`)
}

// ── Sessions API ─────────────────────────────────────────────────────────────

/**
 * 建会话。传 `sopName` 就绑定那份 SOP，起点由它的 `entry` 定。
 *
 * `workspaceRoot` 一起提交：后端先校验目录再建，填错了这里就报错，
 * 不会建出一个「第一轮工具全废」的会话。
 */
export async function createSession(data: {
  sopName: string
  title?: string
  workspaceRoot?: string | null
}): Promise<{ id: string }> {
  const resp = await fetch('/api/sessions', {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({
      sop_name: data.sopName,
      title: data.title ?? '',
      workspace_root: data.workspaceRoot ?? null,
    }),
  })
  // 后端的错误文案（SOP 不存在 / 不是目录）比前端另编一套准，原样抛出。
  if (!resp.ok) throw new Error(await resp.text())
  return resp.json()
}

export async function fetchSessions(): Promise<SessionInfo[]> {
  const resp = await fetch('/api/sessions')
  if (!resp.ok) throw new Error(`Failed to fetch sessions: ${resp.status}`)
  return resp.json()
}

export async function fetchSession(id: string): Promise<SessionDetail> {
  const resp = await fetch(`/api/sessions/${id}`)
  if (!resp.ok) throw new Error(`Failed to fetch session: ${resp.status}`)
  return resp.json()
}

export async function deleteSession(id: string): Promise<void> {
  const resp = await fetch(`/api/sessions/${id}`, { method: 'DELETE' })
  if (!resp.ok) throw new Error(`Failed to delete session: ${resp.status}`)
}

// ── 消息标记 / 分叉 API ──────────────────────────────────────────────────────

/** 一条消息的处理动作。NULL = 没标记（用户消息走窗口默认；助手跟随同轮）。 */
export type MessageAction = 'keep' | 'exclude' | 'compress' | 'summarize'

/** 会话轮概览：每轮的参考信息。 */
export interface TurnSummary {
  /** 第几轮（1-based，和窗口边界同一套编号）。 */
  turn_no: number
  anchor_id: string
  preview: string
  tool_count: number
  tokens: number
}

/** 给一条消息设标记。`action` 为 null 表示清除标记。 */
export async function setMessageAction(
  messageId: string,
  action: MessageAction | null,
  summarizeText?: string,
): Promise<{ ok: boolean; action: string | null }> {
  const resp = await fetch(`/api/messages/${messageId}/action`, {
    method: 'PUT',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ action, summarize_text: summarizeText }),
  })
  if (!resp.ok) throw new Error(`Failed to set message action: ${resp.status}`)
  return resp.json()
}

/** 批量给一批消息设标记。`action` 为 null 表示清除。 */
export async function setMessageActions(
  ids: string[],
  action: MessageAction | null,
): Promise<{ ok: boolean; action: string | null; count: number }> {
  const resp = await fetch('/api/messages/actions', {
    method: 'PUT',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ ids, action }),
  })
  if (!resp.ok) throw new Error(`Failed to set message actions: ${resp.status}`)
  return resp.json()
}

export async function fetchSessionTurns(sessionId: string): Promise<TurnSummary[]> {
  const resp = await fetch(`/api/sessions/${sessionId}/turns`)
  if (!resp.ok) throw new Error(`Failed to fetch session turns: ${resp.status}`)
  return resp.json()
}

export async function fetchContextTokens(sessionId: string): Promise<{ total: number }> {
  const resp = await fetch(`/api/sessions/${sessionId}/context-tokens`)
  if (!resp.ok) throw new Error(`Failed to fetch context tokens: ${resp.status}`)
  return resp.json()
}

/** 设窗口两个轮次边界。 */
export async function setWindows(
  sessionId: string,
  winFrom: number,
  winSummarize: number,
): Promise<{ ok: boolean }> {
  const resp = await fetch(`/api/sessions/${sessionId}/windows`, {
    method: 'PUT',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ win_from: winFrom, win_summarize: winSummarize }),
  })
  if (!resp.ok) throw new Error(`Failed to set windows: ${resp.status}`)
  return resp.json()
}

/** 分支：真分叉出来的分支（根分支不返回，根 = null）。 */
export interface Branch {
  id: string
  session_id: string
  fork_at: string
  created_at: string
}

export async function listBranches(sessionId: string): Promise<{ branches: Branch[] }> {
  const resp = await fetch(`/api/sessions/${sessionId}/branches`)
  if (!resp.ok) throw new Error(`Failed to list branches: ${resp.status}`)
  return resp.json()
}

/** 从某条消息分叉出新分支，并切过去。 */
export async function createBranch(
  sessionId: string,
  forkAt: string,
): Promise<{ branch_id: string }> {
  const resp = await fetch(`/api/sessions/${sessionId}/branches`, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ fork_at: forkAt }),
  })
  if (!resp.ok) throw new Error(`Failed to create branch: ${resp.status}`)
  return resp.json()
}

/** 切当前分支；`null` = 回到根分支。 */
export async function setActiveBranch(
  sessionId: string,
  branchId: string | null,
): Promise<{ ok: boolean; active_branch_id: string | null }> {
  const resp = await fetch(`/api/sessions/${sessionId}/active-branch`, {
    method: 'PUT',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ branch_id: branchId }),
  })
  if (!resp.ok) throw new Error(`Failed to set active branch: ${resp.status}`)
  return resp.json()
}


/**
 * 带状态码的 HTTP 错误。只有需要**分辨**失败原因的调用才用它 ——
 * 比如绑定写入：409（实例掉线了，该刷新插件列表）和 404（会话没了，该重载会话）
 * 要做的事完全不同，压成一个 `Error` 就分不出来了。
 */
export class HttpError extends Error {
  constructor(
    readonly status: number,
    message: string,
  ) {
    super(message)
    this.name = 'HttpError'
  }
}

async function errorFrom(resp: Response, fallback: string): Promise<HttpError> {
  const body = await resp.text()
  return new HttpError(resp.status, body || `${fallback}: ${resp.status}`)
}

// ── 状态勾选 / 实例绑定 ──────────────────────────────────────────────────────

/**
 * 设置会话级的状态勾选覆盖。
 *
 * `states` 传 `null` = 恢复「跟随角色默认」，传 `[]` = 明确一个都不要。
 * **两者都要能发**，所以这里不能用 `if (states)` 之类的判断。
 */
export async function setStateSelection(
  sessionId: string,
  states: string[] | null,
): Promise<{ ok: boolean; state_selection: string[] | null }> {
  const resp = await fetch(`/api/sessions/${sessionId}/state-selection`, {
    method: 'PUT',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ states }),
  })
  if (!resp.ok) throw await errorFrom(resp, 'Failed to set state selection')
  return resp.json()
}

/**
 * 设置本会话在某个插件上操作哪一个实例。
 *
 * `instanceId` 传 `null` = 清掉绑定、交回系统自动决定（面板上的「自动」）。
 * 注意「清掉」**不等于**「插件不能用了」：只剩一个实例在线时系统照样会用那一个。
 *
 * 失败时抛 [`HttpError`]：409 = 那个实例不在线（服务端的消息里会列出在线的），
 * 404 = 会话不存在。
 */
export async function setPluginBinding(
  sessionId: string,
  pluginId: string,
  instanceId: string | null,
): Promise<{
  ok: boolean
  plugin_id: string
  instance_id: string | null
  bindings: Record<string, string>
}> {
  const resp = await fetch(`/api/sessions/${sessionId}/plugin-bindings`, {
    method: 'PUT',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ plugin_id: pluginId, instance_id: instanceId }),
  })
  if (!resp.ok) throw await errorFrom(resp, 'Failed to set plugin binding')
  return resp.json()
}

/** 探测结果。值的**原始 JSON** 在 `values` 里，前端拿它喂沙箱 `view_html`。 */
export interface StateProbeResult {
  /** 全部 key 都取到了实时值才为 true。插件离线或超时时为 false */
  ok: boolean
  online: boolean
  plugin_id: string
  instance_id: string
  values: Record<string, unknown>
  /** 值来自实时 `state.get` */
  live_keys: string[]
  /** 值来自插件主动推的快照，可能略旧 */
  snapshot_keys: string[]
  /** 两个来源都没有 —— 此刻拿不到值 */
  missing: string[]
  /** 值过长、已被替换成截断说明的 key */
  truncated: string[]
  /** 因总量上限被丢掉的 key（按 key 顺序从后往前丢，所以是确定的） */
  omitted: string[]
  /** 请求里给的、但该插件没有声明的 key */
  unknown_keys: string[]
  error: string | null
}

/**
 * 「现在取一次」—— 按需取某个实例此刻的权威状态值。
 *
 * 与每轮注入走的是**同一份**取值规则（后端 `plugins::probe`），所以面板显示的就是
 * 模型看到的东西。`keys` 省略 = 该插件声明的全部状态。
 *
 * 不需要会话：面板可能正在显示用户**刚在下拉框里选中、还没保存**的实例，
 * 所以这里按 `(plugin_id, instance_id)` 直接寻址。
 *
 * 实例离线时接口返回 **200 + `ok:false`**（不是 4xx）—— 那是查看一个陈旧面板时的
 * 正常情况，不是错误。
 */
export async function probeStates(
  pluginId: string,
  instanceId: string | null,
  keys?: string[],
): Promise<StateProbeResult> {
  const resp = await fetch(`/api/plugins/${pluginId}/state-probe`, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ instance_id: instanceId, keys: keys ?? [] }),
  })
  if (!resp.ok) throw await errorFrom(resp, 'Failed to probe states')
  return resp.json()
}

// ── Tool Approval ────────────────────────────────────────────────────────────

export async function approveTool(
  sessionId: string,
  messageId: string,
  tool_use_id: string,
  approved: boolean,
  reason?: string,
): Promise<{ ok: boolean; tool_use_id: string; live: boolean }> {
  const resp = await fetch('/api/chat/approve', {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({
      session_id: sessionId,
      message_id: messageId,
      tool_use_id: tool_use_id,
      approved,
      reason: reason ?? null,
    }),
  })
  if (!resp.ok) throw new Error(`Failed to approve tool: ${resp.status}`)
  return resp.json()
}

// ── Abort ────────────────────────────────────────────────────────────────────

/**
 * 中断某会话正在跑的这一轮。
 *
 * **关流不等于中断** —— agent loop 现在归后端 `RunManager` 管，不跟连接同生共死。
 * 前端关掉 `EventSource` 只是「我不看了」，loop 会继续调 LLM、继续写库。
 * 所以「停止」必须显式发这个请求。
 */
export async function abortRun(sessionId: string): Promise<{ aborted: boolean }> {
  const resp = await fetch('/api/chat/abort', {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ session_id: sessionId }),
  })
  if (!resp.ok) throw new Error(`Failed to abort: ${resp.status}`)
  return resp.json()
}

// ── SSE Streaming ────────────────────────────────────────────────────────────

export interface ChatCallbacks {
  onSessionId: (id: string) => void
  onMessageStart: (messageId: string) => void
  onThinking: (thinking: string) => void
  onTextDelta: (text: string) => void
  onToolCall: (id: string, name: string, input: Record<string, unknown>) => void
  onToolResult: (tool_use_id: string, content: string, render: ToolRender | undefined, isError: boolean) => void
  onToolApprovalRequired: (
    messageId: string,
    tool_use_id: string,
    name: string,
    input: Record<string, unknown>,
    preview?: ToolPreview,
  ) => void
  /**
   * 插件实例上下线 / 改名。
   *
   * 注意：这个事件**只在一次对话的流里**到达 —— 没有对话在流式传输时它等于不存在。
   * 所以面板的实时性不能只靠它，轮询才是真正的刷新机制，这里只是让它更跟手。
   */
  onPluginStatus: (event: PluginStatusEvent) => void
  /**
   * 本轮**被中断**（撞上信任度上限，或流没有给出结束标记）。
   *
   * 与 `onError` 分开：这不是错误，是「模型按你给的预算停下了」，
   * 界面该给的是「继续」的入口，而不是一个错误提示。
   */
  onTruncated: (level: number, maxTokens: number, reason: string) => void
  /**
   * **一次** LLM 调用的用量（一轮里几次工具往返就有几条）。
   *
   * 是增量不是累计：会话累计由前端自己攒 —— 加载历史时从每条消息的用量列求和，
   * 流式时逐条累加。两处口径一致，就不会出现「刷新一下数字就变了」。
   */
  onUsage: (usage: TokenUsage) => void
  onDone: () => void
  onError: (message: string) => void
}

/**
 * 发送用户消息 —— **走 POST body，不走 URL**。
 *
 * 消息曾经被塞进 SSE 的 query string，因为 `EventSource` 只会发 GET。但请求行有
 * 硬上限（Vite dev proxy 16 KiB、hyper `MAX_URI_LEN` 65 534），中文百分号编码后
 * 一个字占 9 字符，约 1 800 个汉字就把请求撑爆 —— 431/414 在 HTTP 解析层就拒绝，
 * 后端 router 根本没被调用，于是没日志、没 SSE、消息也不落库。
 *
 * 所以拆两步：先 POST 拿到 `session_id`（这一步同时把消息写进 DB），
 * 再用 [`openChatStream`] 开流。流上只留 id、开关这类短参数。
 */
export async function postMessage(
  sessionId: string | null,
  message: string,
  bindings?: Record<string, string>,
  imageAssetIds?: string[],
): Promise<{ session_id: string; message_id: string }> {
  const resp = await fetch('/api/chat/message', {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({
      session_id: sessionId,
      message,
      // 只传 id，不传数据 —— 图片本体在上传时已经落盘了（见 uploadAsset）
      image_asset_ids: imageAssetIds?.length ? imageAssetIds : undefined,
      // 只在新建会话（sessionId 为空）时带绑定，后端对已有会话会忽略
      bindings: sessionId ? undefined : bindings,
    }),
  })
  if (!resp.ok) throw await errorFrom(resp, 'Failed to send message')
  return resp.json()
}

// ── 图片素材 ────────────────────────────────────────────────────────────────

export interface UploadedAsset {
  asset_id: string
  media_type: string
  width: number
  height: number
  size: number
}

/**
 * 上传一张图，拿到可随消息引用的 `asset_id`。
 *
 * 与发消息是**两步**：图先传上来，`postMessage` 只带 id。这样消息接口的 body
 * 始终是小的 JSON，不用背 multipart，也不用把 base64 塞进回调链。
 */
export async function uploadAsset(file: File | Blob): Promise<UploadedAsset> {
  const form = new FormData()
  // 文件名不参与服务端决策（后端按内容判类型），给个占位即可。
  form.append('file', file, 'image')
  const resp = await fetch('/api/assets', { method: 'POST', body: form })
  if (!resp.ok) throw await errorFrom(resp, '图片上传失败')
  return resp.json()
}

/** 图片的取回地址。`asset_id` 内容不可变，可长缓存。 */
export function assetUrl(assetId: string): string {
  return `/api/assets/${assetId}`
}

// ── 启动一轮（不订阅） ──────────────────────────────────────────────────────

export interface StartRunOptions {
  thinkingEnabled?: boolean
  modelId?: string
  trustLevel?: number
}

/**
 * **只负责启动**这一轮的 agent loop，事件通过 `/api/ws` 订阅接收。
 *
 * 以前是「开 `EventSource` = 既启动又接收」，两者绑死带来两个问题：刷新之后
 * 没法只订阅不重启，且订阅只能有一条。现在拆开了：这里发一个请求让后端跑起来，
 * 跑出来的事件走 WS，可以多端同看、断了能接。
 *
 * 用 `fetch` 而非 `EventSource`：不需要读响应体，只要「请求到达后端」这个事实。
 * 响应在 run 跑完前不会返回 —— 所以用 `keepalive` 让它别因为导航中断，
 * 并且不 await。
 */
export function startRun(sessionId: string, opts: StartRunOptions = {}): Promise<void> {
  const params = new URLSearchParams({ session_id: sessionId })
  if (opts.thinkingEnabled !== undefined) params.set('thinking_enabled', String(opts.thinkingEnabled))
  if (opts.modelId) params.set('model_id', opts.modelId)
  if (opts.trustLevel !== undefined) params.set('trust_level', String(opts.trustLevel))

  // 返回 promise：后端 handler 里**先建 run 再返回响应**，所以它兑现时 run 一定
  // 已经存在。调用方必须等它，再订阅 —— 反了就会撞上「该会话没有进行中的对话」。
  return fetch(`/api/chat/stream?${params.toString()}`, { method: 'GET' }).then(() => undefined)
}

/**
 * 打开会话的 SSE 流，跑 agent loop。
 *
 * @deprecated 改走 `startRun` + `/api/ws`。保留是因为撤掉它要和 `ChatView` 的
 * 重写一起做，不是为了兼容。
 */
export function openChatStream(
  sessionId: string,
  callbacks: ChatCallbacks,
  thinkingEnabled?: boolean,
  modelId?: string,
  trustLevel?: number,
): { close: () => void } {
  const params = new URLSearchParams({ session_id: sessionId })
  if (thinkingEnabled !== undefined) params.set('thinking_enabled', String(thinkingEnabled))
  if (modelId) params.set('model_id', modelId)
  // 信任度**总是**发：新建会话时 DB 里还没有这一行，只靠落库会让首条消息
  // 退回默认档（见后端 `ChatQuery::trust_level` 的注释）。
  if (trustLevel !== undefined) params.set('trust_level', String(trustLevel))

  const url = `/api/chat/stream?${params.toString()}`
  const es = new EventSource(url)

  let isDone = false
  let isAborted = false

  function handle(name: string, handler: (data: WsEvent) => void) {
    es.addEventListener(name, (e: MessageEvent) => {
      try {
        const data: WsEvent = JSON.parse(e.data)
        handler(data)
      } catch {
        // skip parse errors
      }
    })
  }

  handle('session', (d) => {
    if (d.session_id) callbacks.onSessionId(d.session_id)
  })
  handle('message_start', (d) => {
    if (d.message_id) callbacks.onMessageStart(d.message_id)
  })
  handle('thinking', (d) => {
    if (d.thinking) callbacks.onThinking(d.thinking)
  })
  handle('text_delta', (d) => {
    if (d.text) callbacks.onTextDelta(d.text)
  })
  handle('tool_call', (d) => {
    if (d.id && d.name) callbacks.onToolCall(d.id, d.name, d.input ?? {})
  })
  handle('tool_result', (d) => {
    if (d.tool_use_id && d.content !== undefined)
      callbacks.onToolResult(d.tool_use_id, d.content, d.render, d.is_error === true)
  })
  handle('tool_approval_required', (d) => {
    if (d.id && d.name)
      callbacks.onToolApprovalRequired(d.message_id ?? '', d.id, d.name, d.input ?? {}, {
        render: d.render,
        summary: d.summary,
      })
  })
  handle('plugin_status', (d) => {
    if (d.event) callbacks.onPluginStatus(d.event)
  })
  handle('truncated', (d) => {
    callbacks.onTruncated(d.level ?? 1, d.max_tokens ?? 0, d.reason ?? 'unknown')
  })
  handle('usage', (d) => {
    callbacks.onUsage({
      input_tokens: d.input_tokens ?? 0,
      output_tokens: d.output_tokens ?? 0,
      cache_read_input_tokens: d.cache_read_input_tokens ?? 0,
      cache_creation_input_tokens: d.cache_creation_input_tokens ?? 0,
    })
  })
  handle('done', () => {
    isDone = true
    callbacks.onDone()
  })
  handle('error', (d) => {
    if (d.message) callbacks.onError(d.message)
  })

  es.onerror = () => {
    if (!isDone && !isAborted) {
      callbacks.onError('SSE 连接异常')
    }
    es.close()
  }

  return {
    close: () => {
      isAborted = true
      es.close()
    },
  }
}
