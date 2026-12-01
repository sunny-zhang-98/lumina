// WebSocket 帧协议 —— 与后端 `src/api/ws/frame.rs` 一一对应。
//
// 这里是**纯数据 + 纯函数**：不碰 socket，不知道重连，不知道业务。能单测。

import type { PluginStatusEvent, WsEvent } from '../chat'

/** 客户端 → 服务端。字段名是 snake_case，跟后端 serde 默认一致，别驼峰化。 */
export type ClientFrame = { type: 'ping' }

/**
 * 服务端 → 客户端。
 *
 * `event` 帧里那个 `event` 字段**嵌了一层**（`frame.event`），跟后端故意的设计对齐 ——
 * 里面是原封不动的 `SseEvent`，和 SSE 时代那套类型一模一样，所以分派逻辑不用重写。
 */
/** 一份 SOP 被外部改了 / 删了。字段与后端 `sop::SopChangedNotice` 一一对应。 */
export interface SopChangedNotice {
  /** SOP 名（等于目录名）。 */
  name: string
  /** 新内容的指纹。`ok: false` 时为空。 */
  fingerprint: string
  /** 内容是否可用。`false` = YAML 坏了（内存里仍是旧版）或文件被删了。 */
  ok: boolean
  /** 文件被删了（与「YAML 坏了」区分：一个是没了，一个是有人在改但改坏了）。 */
  deleted: boolean
  /** `ok: false` 时的逐条原因。 */
  errors: string[]
}

export type ServerFrame =
  | { type: 'event'; session_id: string; seq: number; event: WsEvent }
  | { type: 'plugin_status'; event: PluginStatusEvent }
  | { type: 'user_message'; session_id: string; message: unknown }
  | { type: 'flow_state'; session_id: string; state: unknown }
  | { type: 'sop_changed'; notice: SopChangedNotice }
  | { type: 'pong' }
  | { type: 'error'; message: string }

export function encode(frame: ClientFrame): string {
  return JSON.stringify(frame)
}

/**
 * 解析一帧，坏帧返回 `null` 而不是抛。
 *
 * 握手之后收到的任何一帧坏掉都不该把整条连接弄塌 —— 其他订阅还在跑。
 */
export function decode(raw: string): ServerFrame | null {
  try {
    const parsed = JSON.parse(raw) as { type?: unknown }
    return typeof parsed?.type === 'string' ? (parsed as ServerFrame) : null
  } catch {
    return null
  }
}
