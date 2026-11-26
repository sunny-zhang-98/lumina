// 把「正在跑的这一轮」投影成可渲染的消息列表。
//
// 流式内容在 `RunState.blocks` 里攒，界面画的是 `Message`。中间就差这一层转换。
// 纯函数，不碰任何状态。
//
// 返回的是**数组**：一轮对话里工具往返几次就有几条 assistant 消息，前面的在
// `finished` 里，最后一条正在写。返回单条会让前面的凭空消失。

import type { Message } from './chat'
import type { RunState } from './sessionReducer'

/**
 * `RunState` → 本轮所有 assistant 消息（按产生顺序）。
 *
 * 还没收到 `message_start`（`messageId` 为 null）时只返回 `finished` —— 那时候
 * 连当前气泡都不该出现，没东西可画。
 */
export function runStateToMessages(run: RunState, roleId: string | null): Message[] {
  const out: Message[] = run.finished.map((f) => ({
    id: f.id,
    role: 'assistant',
    // 直接引用 `blocks`：reducer 每个事件都换了新数组，不会和它自己的值打架。
    content: f.blocks,
    timestamp: 0,
    role_id: roleId,
  }))
  if (run.messageId) {
    out.push({
      id: run.messageId,
      role: 'assistant',
      content: run.blocks,
      timestamp: 0,
      role_id: roleId,
    })
  }
  return out
}
