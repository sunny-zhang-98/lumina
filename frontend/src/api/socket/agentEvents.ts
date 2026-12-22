// 「socket 帧」→「`RunEvent`」→「`ChatSessions`」的接线。
//
// 这是**唯一**知道线上格式（`SseEvent` 的驼峰字段、`frame.event` 嵌一层）的地方。
// 下游的 reducer 和 store 都只认自己的窄结构 —— 线上格式改了就只改这个文件。
//
// 副作用也集中在这里：滚动、发浏览器通知、结束回调。reducer / store 保持纯净。

import type { WsEvent, TokenUsage } from '../chat'
import type { ChatSessions, SessionRuntime } from '../chatSessions'
import type { RunEvent } from '../sessionReducer'
import type { AgentSocket } from './connection'

/** 把一帧 `SseEvent` 映射成 reducer 认的事件。返回 null 表示这帧不归 reducer 管。 */
export function toRunEvent(event: WsEvent): RunEvent | null {
  switch (event.type) {
    case 'message_start':
      return event.message_id ? { type: 'message_start', messageId: event.message_id } : null
    case 'thinking':
      return event.thinking ? { type: 'thinking', thinking: event.thinking } : null
    case 'text_delta':
      return event.text ? { type: 'text_delta', text: event.text } : null
    case 'tool_call':
      return event.id && event.name
        ? { type: 'tool_call', id: event.id, name: event.name, input: event.input ?? {} }
        : null
    case 'tool_result':
      return event.tool_use_id && event.content !== undefined
        ? {
            type: 'tool_result',
            toolUseId: event.tool_use_id,
            content: event.content,
            // 图片单独一段发（不塞进 `content` 文本），这里原样透给 reducer。
            images: event.images,
            render: event.render,
            isError: event.is_error === true,
            // 元工具（`tool.invoke`）真正干活的工具名。漏了它，卡片只能等
            // 整轮结束重新读库才换名字 —— 工具跑得久就一直显示 `tool.invoke`。
            displayName: event.display_name,
          }
        : null
    case 'tool_approval_required':
      return event.id
        ? {
            type: 'tool_approval_required',
            toolUseId: event.id,
            previewData: event.preview_data,
            policy_note: event.policy_note,
            danger: event.danger,
          }
        : null
    case 'tool_approval_settled':
      return event.tool_use_id
        ? {
            type: 'tool_approval_settled',
            toolUseId: event.tool_use_id,
            approved: event.approved === true,
            by: event.by ?? 'host',
          }
        : null
    case 'usage':
      return {
        type: 'usage',
        usage: {
          input_tokens: event.input_tokens ?? 0,
          output_tokens: event.output_tokens ?? 0,
          cache_read_input_tokens: event.cache_read_input_tokens ?? 0,
          cache_creation_input_tokens: event.cache_creation_input_tokens ?? 0,
        } satisfies TokenUsage,
      }
    case 'truncated':
      return {
        type: 'truncated',
        level: event.level ?? 1,
        maxTokens: event.max_tokens ?? 0,
        // 归一化放在这一层（唯一知道线上格式的地方），reducer 只认两个值
        reason: event.reason === 'max_tokens' ? 'max_tokens' : 'unknown',
      }
    case 'done':
      return { type: 'done' }
    case 'error':
      return { type: 'error', message: event.message ?? 'unknown', code: event.code }
    default:
      // `session` 的 id 早由 POST 返回，`plugin_status` 是连接级的
      return null
  }
}

export interface AgentEventsOptions {
  socket: AgentSocket
  sessions: ChatSessions
  /** 一轮结束时回调（调用方把 `run.blocks` 并进消息列表）。 */
  onRunEnd?: (sessionId: string, runtime: SessionRuntime) => void
  /** 需要用户注意时回调（进等审批 / 出错 / 别的会话跑完）。 */
  onAttention?: (sessionId: string, runtime: SessionRuntime) => void
  /**
   * 收到 `tool_result`，但这一轮的 `run.blocks` 里没有对应的 `tool_use`。
   *
   * 只有「刷新过页面」才会这样：刷新后 `run` 是空的，界面上的卡片来自读库的
   * `messages`，而 reducer 只认 `run.blocks` —— 它改不到那张卡上。
   * 调用方需要自己去 `messages` 里把这张卡改成已结算。
   */
  onOrphanToolResult?: (sessionId: string, toolUseId: string, isError: boolean) => void
}

export function agentEvents(opts: AgentEventsOptions) {
    opts.socket.onFrame((frame) => {
        // `plugin_status` 是连接级的，不挂在任何会话上 —— 由面板自己订阅，
        // 这里不管，免得把「插件上线」算成某个会话的未读。
        if (frame.type !== 'event') return
        const runEvent = toRunEvent(frame.event)
        if (!runEvent) return

        const rt = opts.sessions.apply(frame.session_id, frame.seq, runEvent)

        // 刷新过页面时 `run.blocks` 是空的，`tool_result` 找不到属主 ——
        // reducer 改不动界面上的卡，那条只能由调用方去 `messages` 里补。
        if (runEvent.type === 'tool_result') {
            const hasOwner = rt.run.blocks.some(
                (b) => b.type === 'tool_use' && b.id === runEvent.toolUseId,
            )
            if (!hasOwner) {
                opts.onOrphanToolResult?.(frame.session_id, runEvent.toolUseId, runEvent.isError)
            }
        }

        if (runEvent.type === 'done' || runEvent.type === 'error') {
            opts.onRunEnd?.(frame.session_id, rt)
        }
        if (
            runEvent.type === 'tool_approval_required' ||
            runEvent.type === 'error' ||
            (runEvent.type === 'done' && frame.session_id !== opts.sessions.active)
        ) {
            opts.onAttention?.(frame.session_id, rt)
        }
    })
}


