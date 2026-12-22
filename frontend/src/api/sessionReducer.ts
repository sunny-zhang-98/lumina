// 会话运行的**纯状态机**：`(state, event) => state`。
//
// 从 ChatView 那 1700 行里切出来的核心一块。这里不许碰 DOM、不许发请求、不许
// 读全局 —— 所有输入都从参数来，所有输出都在返回值里。于是它能直接单测，
// 而「滚动到底」「发通知」这些副作用留在 `useAgentEvents` 里。
//
// 状态只描述**正在进行的一轮**，不装历史消息（历史在 DB，刷新后重新 load）。
// 这样刷新时的恢复路径只有一条：load 历史 → 若 run 还活着就订阅它。

import type { ContentBlock, ErrorCode, TokenUsage, ToolRender, ToolResultImage } from './chat'
import { renderMarkdown } from '../utils/markdown'

export type RunPhase = 'idle' | 'streaming' | 'awaiting_approval' | 'done' | 'error'

/** 本轮里已经写完的一条 assistant 消息（气泡里要常驻显示）。 */
export interface FinishedMessage {
  id: string
  blocks: ContentBlock[]
}

export interface RunState {
  phase: RunPhase
  /** 后端分配的 assistant 消息 id，`message_start` 之前是 null */
  messageId: string | null
  /** 本轮已累积的 content blocks */
  blocks: ContentBlock[]
  /**
   * 本轮**已经写完**的 assistant 消息。
   *
   * 一轮对话里工具往返几次就有几条 assistant 消息，每条都从 `message_start`
   * 开始。这些是前面的，必须留着 —— 否则界面上只剩最后一条，前面的回答和
   * 工具调用会凭空消失。
   */
  finished: FinishedMessage[]
  /**
   * 本轮**新增**的用量。增量，不是会话总计 —— 会话累计由 store 负责
   * （历史消息的用量从 DB 求和，流式部分从这里加，两处口径一致）。
   */
  usage: TokenUsage
  /** 此刻在等审批的 tool_use id 们。空数组表示不需要等人。 */
  pendingApprovals: string[]
  /** `phase === 'error'` 时的原因 */
  error: string | null
  /** 错误的分类，决定错误块里显示哪种引导 */
  errorCode: ErrorCode | null
}

export const IDLE: RunState = {
  phase: 'idle',
  messageId: null,
  blocks: [],
  finished: [],
  usage: { input_tokens: 0, output_tokens: 0, cache_read_input_tokens: 0, cache_creation_input_tokens: 0 },
  pendingApprovals: [],
  error: null,
  errorCode: null,
}

/**
 * reducer 接受的事件 —— 就是它需要的那些字段的一个扁平视图，不是完整的 `SseEvent`。
 *
 * 用窄结构而不是直接吃 `SseEvent`：这样测试里造数据只要写三个字段，
 * 而 `useAgentEvents` 负责把 `SseEvent` 映射过来（唯一知道线上格式的地方）。
 */
export type RunEvent =
  | { type: 'message_start'; messageId: string }
  | { type: 'thinking'; thinking: string }
  | { type: 'text_delta'; text: string }
  | { type: 'tool_call'; id: string; name: string; input: Record<string, unknown> }
  | {
      type: 'tool_result'
      toolUseId: string
      content: string
      /** 结果里附带的图片（`fs.read_image`）。无图时为空/undefined。 */
      images?: ToolResultImage[]
      render?: ToolRender
      isError: boolean
      /** 元工具真正调用的内层工具名；普通工具为 undefined。 */
      displayName?: string
    }
  | {
      type: 'tool_approval_required'
      toolUseId: string
      /** 预览数据（纯 JSON），配 `tpl.preview` 渲染 */
      previewData?: unknown
      /** 策略给出的原因（危险 / ask 原因） */
      policy_note?: string
      /** 是否危险升级的审批 */
      danger?: boolean
    }
  | { type: 'tool_approval_settling'; toolUseId: string }
  /** 某条审批已被决定（宿主按钮 or 插件 `tool.approval`）—— 收起另一侧卡片 */
  | { type: 'tool_approval_settled'; toolUseId: string; approved: boolean; by: string }
  | { type: 'usage'; usage: TokenUsage }  | { type: 'truncated'; level: number; maxTokens: number; reason: string }
  | { type: 'done' }
  | { type: 'error'; message: string; code?: ErrorCode }

/**
 * 追加或就地更新最后一个块。
 *
 * `text_delta` 和 `thinking` 都是**流式拼接**，一条一条来：最后一块类型对就拼上去，
 * 否则新起一块。拼的时候同步更新 `html` —— 渲染在产生时做一次，展示层直接 `v-html`。
 */
function appendOrExtend(
  blocks: ContentBlock[],
  extend: (last: ContentBlock) => ContentBlock | null,
  create: () => ContentBlock,
): ContentBlock[] {
  const last = blocks[blocks.length - 1]
  if (last) {
    const extended = extend(last)
    if (extended) return [...blocks.slice(0, -1), extended]
  }
  return [...blocks, create()]
}

export function sessionReducer(state: RunState, event: RunEvent): RunState {
  switch (event.type) {
    case 'message_start':
      // 上一条收到了新的 `message_start` 就算写完了，收进 `finished` 留着显示。
      // 只有「上一条根本没内容」时才不保留 —— 那种通常是停止后立刻重发的残留。
      return {
        ...IDLE,
        phase: 'streaming',
        messageId: event.messageId,
        finished:
          state.messageId && state.blocks.length > 0
            ? [...state.finished, { id: state.messageId, blocks: state.blocks }]
            : state.finished,
      }

    case 'thinking':
      return {
        ...state,
        blocks: appendOrExtend(
          state.blocks,
          (last) =>
            last.type === 'thinking' ? { ...last, thinking: last.thinking + event.thinking } : null,
          () => ({ type: 'thinking', thinking: event.thinking }),
        ),
      }

    case 'text_delta':
      return {
        ...state,
        blocks: appendOrExtend(
          state.blocks,
          (last) =>
            last.type === 'text'
              ? { ...last, text: last.text + event.text, html: renderMarkdown(last.text + event.text) }
              : null,
          () => ({ type: 'text', text: event.text, html: renderMarkdown(event.text) }),
        ),
      }

    case 'tool_call':
      return {
        ...state,
        blocks: [
          ...state.blocks,
          { type: 'tool_use', id: event.id, name: event.name, input: event.input },
        ],
      }

    case 'tool_result':
      return {
        ...state,
        // tool_use 在同一个 `blocks` 里，按 id 找到它补审批状态；
        // 找不到（比如刷新后中途接上）就只追加结果，别报错
        blocks: [
          ...state.blocks.map((b) =>
            b.type === 'tool_use' && b.id === event.toolUseId ? { ...b, approvalStatus: 'approved' as const } : b,
          ),
          {
            type: 'tool_result',
            tool_use_id: event.toolUseId,
            content: event.content,
            // 有图才带这个字段 —— 与读库路径（`messageShape`）保持一致，
            // 展示层只需判断 `images?.length`。
            ...(event.images?.length ? { images: event.images } : {}),
            render: event.render,
            is_error: event.isError,
            display_name: event.displayName,
          },
        ],
        pendingApprovals: state.pendingApprovals.filter((id) => id !== event.toolUseId),
      }

    case 'tool_approval_required':
      return {
        ...state,
        phase: 'awaiting_approval',
        blocks: state.blocks.map((b) =>
          b.type === 'tool_use' && b.id === event.toolUseId
            ? {
                ...b,
                approvalStatus: 'pending' as const,
                previewData: event.previewData ?? b.previewData,
                danger: event.danger || undefined,
                policyNote: event.policy_note || undefined,
              }
            : b,
        ),
        pendingApprovals: state.pendingApprovals.includes(event.toolUseId)
          ? state.pendingApprovals
          : [...state.pendingApprovals, event.toolUseId],
      }

    case 'tool_approval_settling':
      // 用户点了确认/拒绝，请求已发出，结果还没回来。本地先把它从「待确认」
      // 上摘下来 —— 否则慢工具执行期间按钮一直在，用户能点第二下。
      // 后端也有执行中守卫，但让用户看见按钮还亮着就是错的。
      return {
        ...state,
        phase: state.pendingApprovals.length > 1 ? 'awaiting_approval' : 'streaming',
        blocks: state.blocks.map((b) =>
          b.type === 'tool_use' && b.id === event.toolUseId
            ? { ...b, approvalStatus: 'running' as const }
            : b,
        ),
        pendingApprovals: state.pendingApprovals.filter((id) => id !== event.toolUseId),
      }

    case 'tool_approval_settled':
      // 审批已被决定（宿主点了按钮，或插件回了 `tool.approval`）：双通道并行、
      // 先到先得 —— 这条事件就是让**另一侧**的卡片收起来。结果随后由
      // `tool_result` 或 `done` 带来，这里只改审批状态。
      return {
        ...state,
        phase:
          state.pendingApprovals.filter((id) => id !== event.toolUseId).length > 0
            ? 'awaiting_approval'
            : 'streaming',
        blocks: state.blocks.map((b) =>
          b.type === 'tool_use' && b.id === event.toolUseId
            ? {
                ...b,
                approvalStatus: event.approved ? ('approved' as const) : ('denied' as const),
              }
            : b,
        ),
        pendingApprovals: state.pendingApprovals.filter((id) => id !== event.toolUseId),
      }

    case 'usage':
      // 一轮里有几次工具往返就有几条 usage，逐条累加
      return { ...state, usage: sumUsage(state.usage, event.usage) }

    case 'truncated':
      return {
        ...state,
        blocks: [
          ...state.blocks,
          {
            type: 'truncated',
            level: event.level,
            maxTokens: event.maxTokens,
            reason: event.reason === 'max_tokens' ? 'max_tokens' : 'unknown',
          },
        ],
      }

    case 'done':
      // 保留 blocks / usage —— 调用方还要拿它们把这一轮并进消息列表。
      // 只把「还在进行中」的标志收掉。
      //
      // 出错时 `done` 紧跟在 `error` 后面来（`RunGuard::drop` 补的），**不能**
      // 把 `phase` 从 'error' 覆盖成 'done' —— 界面就是靠 `phase === 'error'`
      // 才显示那条错误提示的（`ChatView` 的 `runError`）。覆盖掉了错误就没了。
      if (state.phase === 'error') return { ...state, pendingApprovals: [] }
      return { ...state, phase: 'done', pendingApprovals: [] }

    case 'error':
      return {
        ...state,
        phase: 'error',
        error: event.message,
        errorCode: event.code ?? null,
      }
  }
}

function sumUsage(a: TokenUsage, b: TokenUsage): TokenUsage {
  return {
    input_tokens: a.input_tokens + b.input_tokens,
    output_tokens: a.output_tokens + b.output_tokens,
    cache_read_input_tokens: a.cache_read_input_tokens + b.cache_read_input_tokens,
    cache_creation_input_tokens: a.cache_creation_input_tokens + b.cache_creation_input_tokens,
  }
}
