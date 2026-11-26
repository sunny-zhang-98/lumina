// 纯粹的连接层：连上去、断了退避重连、心跳、看门狗。
//
// **不认识业务** —— 不知道什么叫 session，也不知道 `SseEvent` 有哪些字段。
// 上面的订阅/归约逻辑在 `subscriptions.ts` 里。这样拆的好处是这一层能用
// mock WebSocket 单测，而它是整套东西里最容易写错的部分。

import { decode, encode, type ClientFrame, type ServerFrame } from './frames'

export type ConnectionState = 'idle' | 'connecting' | 'open' | 'reconnecting' | 'closed'

/** 应用层心跳间隔。后端 45 秒收不到任何帧就断，这里留一半余量。 */
const PING_INTERVAL_MS = 20_000
/** 多久没收到任何帧判定连接已死。**必须 ≥ 后端 `IDLE_TIMEOUT`(45s)**，抢在前面重连只会白抖。 */
const WATCHDOG_MS = 45_000
const WATCHDOG_TICK_MS = 5_000
const RECONNECT_BASE_MS = 500
const RECONNECT_MAX_MS = 15_000

function defaultUrl(): string {
  const proto = location.protocol === 'https:' ? 'wss:' : 'ws:'
  return `${proto}//${location.host}/api/ws`
}

export class AgentSocket {
  private ws: WebSocket | null = null
  private current: ConnectionState = 'idle'
  private attempts = 0
  private reconnectTimer: ReturnType<typeof setTimeout> | null = null
  private pingTimer: ReturnType<typeof setInterval> | null = null
  private watchdogTimer: ReturnType<typeof setInterval> | null = null
  private lastFrameAt = 0
  /** 主动 close 之后不再重连。组件卸载走这条。 */
  private stopped = false

  private frameListeners: ((frame: ServerFrame) => void)[] = []
  private stateListeners: ((state: ConnectionState) => void)[] = []

  constructor(private readonly url: string = defaultUrl()) {}

  get state(): ConnectionState {
    return this.current
  }

  onFrame(cb: (frame: ServerFrame) => void): () => void {
    this.frameListeners.push(cb)
    return () => {
      this.frameListeners = this.frameListeners.filter((f) => f !== cb)
    }
  }

  onState(cb: (state: ConnectionState) => void): () => void {
    this.stateListeners.push(cb)
    return () => {
      this.stateListeners = this.stateListeners.filter((f) => f !== cb)
    }
  }

  connect(): void {
    if (this.ws || this.stopped) return
    this.setState(this.attempts === 0 ? 'connecting' : 'reconnecting')

    const ws = new WebSocket(this.url)
    this.ws = ws
    this.lastFrameAt = Date.now()

    ws.onopen = () => {
      this.attempts = 0
      this.lastFrameAt = Date.now()
      this.setState('open')
      this.startHeartbeat()
    }

    ws.onmessage = (ev: MessageEvent) => {
      this.lastFrameAt = Date.now()
      const frame = decode(typeof ev.data === 'string' ? ev.data : '')
      // 坏帧丢掉就行，别让一个解析失败掀掉整条连接
      if (frame) for (const fn of this.frameListeners) fn(frame)
    }

    ws.onclose = () => {
      this.stopHeartbeat()
      this.ws = null
      if (this.stopped) {
        this.setState('closed')
        return
      }
      this.scheduleReconnect()
    }

    // `onerror` 不处理：浏览器保证 error 之后一定跟一个 close，
    // 在 close 里统一走重连，免得两条路径各重连一次。
  }

  /** 发一帧。返回 false 表示现在没连上（调用方该等 `onState('open')` 后重发）。 */
  send(frame: ClientFrame): boolean {
    if (!this.ws || this.ws.readyState !== WebSocket.OPEN) return false
    this.ws.send(encode(frame))
    return true
  }

  close(): void {
    this.stopped = true
    this.stopHeartbeat()
    if (this.reconnectTimer) {
      clearTimeout(this.reconnectTimer)
      this.reconnectTimer = null
    }
    this.ws?.close()
    this.ws = null
    this.setState('closed')
  }

  private scheduleReconnect(): void {
    this.attempts += 1
    // 指数退避 + 抖动：多个标签页同时断线时不会齐步走，把刚起来的服务端又打穿
    const backoff = Math.min(RECONNECT_BASE_MS * 2 ** (this.attempts - 1), RECONNECT_MAX_MS)
    const delay = backoff * (0.5 + Math.random() * 0.5)
    this.setState('reconnecting')
    this.reconnectTimer = setTimeout(() => {
      this.reconnectTimer = null
      this.connect()
    }, delay)
  }

  private startHeartbeat(): void {
    this.stopHeartbeat()
    // 应用层 ping：浏览器的 WebSocket API 看不到协议层 ping/pong，
    // 只能自己发一个，让服务端的读超时和这边的看门狗都有东西可数。
    this.pingTimer = setInterval(() => this.send({ type: 'ping' }), PING_INTERVAL_MS)
    this.watchdogTimer = setInterval(() => {
      if (Date.now() - this.lastFrameAt < WATCHDOG_MS) return
      // 45 秒连个 pong 都没回来 = 半开连接。`close()` 会触发 onclose → 退避重连，
      // 不用另写一套恢复路径。
      console.warn('[ws] 看门狗超时，判定连接已死，强制重连')
      this.ws?.close()
    }, WATCHDOG_TICK_MS)
  }

  private stopHeartbeat(): void {
    if (this.pingTimer) clearInterval(this.pingTimer)
    if (this.watchdogTimer) clearInterval(this.watchdogTimer)
    this.pingTimer = null
    this.watchdogTimer = null
  }

  private setState(next: ConnectionState): void {
    if (this.current === next) return
    this.current = next
    for (const fn of this.stateListeners) fn(next)
  }
}
