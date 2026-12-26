// 全局事件总线。
//
// 为什么需要它：WebSocket 帧只在 `ChatView` 里收得到，但关心这些帧的东西
// 散落在各处 —— SOP 编辑器（`useSopDraft`）、工具面板、流程图…… 它们既够不着
// `ChatView` 里的 `agentSocket`，也不该为了收一条事件去依赖整个聊天页。
//
// 用 `mitt` 而不是 pinia：**store 装状态，bus 发事件**，两者不可互换。
// store 的 `$subscribe` 只能在整份 state 变化后跑回调，没法按事件类型订阅，
// 拿来当 bus 会把状态和通知揉成一团。这里每个事件都是「一次性发生的事实」，
// 不是「当前是什么状态」，所以用 bus。
//
// 一条规矩：**bus 只负责投递，不持有状态**。需要「当前是什么」的，去 store 或接口。
// 订阅方自己决定收到之后做什么（拉接口 / 改本地 / 弹窗）。
//
// 事件与后端 `src/api/ws/frame.rs` 的 `ServerFrame` 一一对应。加帧时两边一起改：
// `composables/agentLink.ts` 里那段 `onFrame` 分派是唯一的「线上格式 → 业务事件」转换点。

import mitt from 'mitt'
import type { SopChangedNotice } from './socket/frames'
import type { PluginStatusEvent, WsEvent } from './chat'

/**
 * 事件表。key 是事件名，value 是载荷类型。
 *
 * 名字与后端帧的 `type` 保持一致（`snake_case`），便于对照着看 ——
 * `plugin_status` 帧来了就 `emit('plugin_status', ...)`，不用记两套名字。
 */
export type BusEvents = {
  /** 一轮对话的事件（文本增量、工具调用、审批请求…）。 */
  event: { session_id: string; seq: number; event: WsEvent }
  /** 插件上线 / 下线。 */
  plugin_status: PluginStatusEvent
  /** 后端以 user 身份落了一条消息（典型是流程发的指令）。 */
  user_message: { session_id: string; message: unknown }
  /** 流程运行态变了（走到新节点 / 结束）。 */
  flow_state: { session_id: string; state: unknown }
  /** 一份 SOP 的文件被外部改了 / 删了。 */
  sop_changed: SopChangedNotice
}

export const bus = mitt<BusEvents>()
