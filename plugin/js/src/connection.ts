/**
 * 一条插件连接的生命周期：连接 → `hello` → `register` → 收发 → 断开 → 重连。
 *
 * 这一层只认帧，不认工具 —— 业务派发由 `plugin.ts` 通过 `handleRequest`
 * 回调接过去。
 *
 * # 为什么读循环不 await 处理器
 *
 * 系统可以**并发**下发多个 `invoke`（协议明确要求支持）。如果读循环 await 处理器
 * 的完成，一个慢 `run()` 就会堵住整条连接，后面的请求只能排队。所以派发出去的
 * Promise 一律不 await，响应由它自己写回。
 */

import {
  type HelloParams,
  type RegisterParams,
  type RegisterResult,
  type ProtocolError,
  PROTOCOL_VERSION,
  classify,
  closeCode,
  method,
} from './protocol'

/** 单帧体积上限，与协议一致（1 MB）。超了服务端会以协议错误断开。 */
const MAX_FRAME_BYTES = 1024 * 1024

const OPEN = 1

/** `hello` / `register` 的应答超时。这两个都在建连后立刻发，正常是毫秒级。 */
const HANDSHAKE_TIMEOUT_MS = 10_000

export type ConnectionStatus = 'connecting' | 'online' | 'offline'

/** 服务端用 `error` 帧拒绝了一个我们发出的请求。 */
export class PluginRequestError extends Error {
  constructor(
    readonly code: string,
    message: string,
    readonly requestedMethod: string,
  ) {
    super(message)
    this.name = 'PluginRequestError'
  }
}

export interface ConnectionOptions {
  /** 形如 `ws://localhost:3000/api/plugin-ws` */
  url: string
  token?: string
  /** 每次（重）连前调用 —— `instance_id` 可能因为被顶替而换掉，不能只算一次 */
  helloParams: () => HelloParams
  registerParams: () => RegisterParams
  /** 系统发来的请求。返回 `undefined` 表示不认识这个方法（会被回 `UNKNOWN_METHOD`） */
  handleRequest: (method: string, params: unknown) => Promise<unknown | undefined>
  /** 系统发来的通知（无 `id`，不期待响应）。不实现就当作意外帧报错 */
  handleNotification?: (method: string, params: unknown) => void
  /** 被同身份的新连接顶替（`4409`）：调用方应当换一个 `instance_id` */
  onSuperseded: () => void
  onRegistered?: (result: RegisterResult) => void
  onError?: (error: Error) => void
  onStatusChange?: (status: ConnectionStatus, reason: string) => void
  /** 注入 WebSocket 实现，便于在非浏览器环境或测试里替换 */
  socketFactory?: (url: string) => WebSocket
  /** 关掉自动重连（默认开） */
  reconnect?: boolean
  /** 退避参数，测试里会调小 */
  backoffBaseMs?: number
  backoffMaxMs?: number
}

interface Pending {
  method: string
  resolve: (value: unknown) => void
  reject: (error: Error) => void
  timer: ReturnType<typeof setTimeout>
}

export class Connection {
  private socket: WebSocket | null = null
  /** 握手完成、可以正常收发了 */
  private ready = false
  private disposed = false
  /** 撞上了确定性的失败（鉴权、协议版本、插件名非法）—— 重连一万次也一样 */
  private fatal = false
  private attempt = 0
  private retryTimer: ReturnType<typeof setTimeout> | undefined
  private nextId = 0
  private readonly pending = new Map<string, Pending>()

  constructor(private readonly opts: ConnectionOptions) {}

  /** 握手完成、连接可用。`instance.update` 之类的东西该不该发就看它。 */
  get online(): boolean {
    return this.ready && this.socket?.readyState === OPEN
  }

  start(): void {
    this.disposed = false
    this.fatal = false
    this.connect()
  }

  /**
   * 主动下线。先发 `bye` 让服务端把这条连接干净地收尾（而不是等它发现对端没了），
   * 然后关闭并且**不再重连**。
   */
  async stop(): Promise<void> {
    this.disposed = true
    clearTimeout(this.retryTimer)
    this.retryTimer = undefined

    if (this.online) {
      try {
        await this.request(method.BYE, undefined, 1000)
      } catch {
        // 服务端来不及应答也无所谓 —— 连接反正要关了
      }
    }

    // ready 先落下来：bye 之后服务端可能自己关，那时 onClose 不该再触发重连
    this.ready = false
    this.disposeSocket('插件主动下线')
  }

  /** 发一个需要应答的请求，按 `id` 配对回来。 */
  request(method: string, params: unknown, timeoutMs = HANDSHAKE_TIMEOUT_MS): Promise<unknown> {
    return new Promise((resolve, reject) => {
      const socket = this.socket
      if (!socket || socket.readyState !== OPEN) {
        reject(new Error(`连接未就绪，无法发送 \`${method}\``))
        return
      }

      const id = `c-${++this.nextId}`
      const frame = { id, method, params }
      const text = JSON.stringify(frame)

      if (text.length > MAX_FRAME_BYTES) {
        // 本地拦下来。放出去的话服务端会以协议错误断开，那条日志指向的是
        // 「协议错误」，而真正的原因是「这个参数太大了」—— 差得很远。
        reject(new Error(`\`${method}\` 的请求体 ${text.length} 字节，超过 1 MB 上限`))
        return
      }

      const timer = setTimeout(() => {
        this.pending.delete(id)
        reject(new Error(`\`${method}\` 超时（${timeoutMs} ms）`))
      }, timeoutMs)

      this.pending.set(id, { method, resolve, reject, timer })
      try {
        socket.send(text)
      } catch (e) {
        clearTimeout(timer)
        this.pending.delete(id)
        reject(e instanceof Error ? e : new Error(String(e)))
      }
    })
  }

  /** 发一条通知（`instance.update`）。没连上就丢掉，返回是否发出。 */
  notify(method: string, params: unknown): boolean {
    const socket = this.socket
    if (!socket || socket.readyState !== OPEN) return false
    const text = JSON.stringify({ method, params })
    if (text.length > MAX_FRAME_BYTES) {
      this.opts.onError?.(new Error(`\`${method}\` 的通知 ${text.length} 字节，超过 1 MB 上限，已丢弃`))
      return false
    }
    try {
      socket.send(text)
      return true
    } catch {
      return false
    }
  }

  // ── 内部 ────────────────────────────────────────────────────────────────

  private connect(): void {
    if (this.disposed) return
    this.setStatus('connecting', this.attempt === 0 ? '首次连接' : `第 ${this.attempt} 次重连`)

    let socket: WebSocket
    try {
      const url = withToken(this.opts.url, this.opts.token)
      socket = this.opts.socketFactory
        ? this.opts.socketFactory(url)
        : new WebSocket(url)
    } catch (e) {
      // 地址本身就不合法（`new WebSocket` 会在这里抛）
      this.reportError(e instanceof Error ? e : new Error(String(e)))
      this.scheduleReconnect()
      return
    }

    this.socket = socket

    // 每条连接自己的「已经收摊了」闸门。`error` 和 `close` 都会指向它 ——
    // 两个事件在浏览器里是**连着来**的，没有这个闸门会重复处理一遍。
    let opened = false
    let terminated = false
    const terminate = (code: number, reason: string) => {
      if (terminated) return
      terminated = true
      this.handleTermination(socket, code, reason)
    }

    socket.onopen = () => {
      opened = true
      void this.handshake(socket)
    }
    socket.onmessage = (event: MessageEvent) => this.onMessage(event.data)
    socket.onclose = (event: CloseEvent) => terminate(event.code, event.reason)

    socket.onerror = () => {
      // 浏览器**不给**任何细节（这是平台限制）：握手被拒（401 / 503）和网络
      // 不可达在这里长得一模一样，只能靠关闭码区分 —— 所以下面按「有没有成功
      // 打开过」分两条路走。
      if (!opened) {
        // 从来没打开过。**这条路是 Node 逼出来的**：undici 的 WebSocket 在
        // 握手被拒时只发 `error`，**不发 `close`**，而且 readyState 永远停在 0。
        // 只等 onclose 的话，令牌打错一个字符就会让插件安静地卡死 ——
        // 没有报错、没有重连、日志里一个字都没有。
        terminate(1006, '握手失败或连接中断')
        return
      }
      // 已经打开过：让随后的 onclose 把**真实的**关闭码带进来。在这里抢先处理
      // 会把它变成没信息的 1006，于是 4401（鉴权）和 4409（被顶替）就全丢了 ——
      // 而那正是最需要分辨的两种。
    }
  }

  private async handshake(socket: WebSocket): Promise<void> {
    try {
      const hello = (await this.request(
        method.HELLO,
        this.opts.helloParams(),
        HANDSHAKE_TIMEOUT_MS,
      )) as { ok?: boolean; instance_id?: string }

      if (hello?.ok !== true) {
        throw new Error(`\`hello\` 未被接受：${JSON.stringify(hello)}`)
      }

      const registered = (await this.request(
        method.REGISTER,
        this.opts.registerParams(),
        HANDSHAKE_TIMEOUT_MS,
      )) as RegisterResult

      if (registered?.ok !== true) {
        throw new Error(`\`register\` 未被接受：${JSON.stringify(registered)}`)
      }

      this.ready = true
      this.attempt = 0
      this.setStatus('online', `${PROTOCOL_VERSION} · 已注册 ${registered.registered.length} 项`)
      this.opts.onRegistered?.(registered)
    } catch (e) {
      // 先分清两种失败。连接在握手**途中**断掉（待发的请求被 `failPending`
      // 一起拒了）不是配置问题，是断线 —— 交给终止路径去退避重连，
      // 在这里标成 fatal 会让一次抖动变成「这个插件再也起不来了」。
      if (this.socket !== socket || socket.readyState !== OPEN) return

      // 剩下的才是服务端**接受了连接、然后用帧拒绝了我们**。原因必定是
      // 确定性的（插件名非法、协议版本不符、名字格式不对），重连不会让结果
      // 变好，所以标成 fatal，避免退化成热重试循环。
      this.fatal = true
      this.reportError(e instanceof Error ? e : new Error(String(e)))
      this.disposeSocket('握手失败')
    }
  }

  private onMessage(data: unknown): void {
    if (typeof data !== 'string') {
      // 协议只走文本帧
      return
    }

    let frame: unknown
    try {
      frame = JSON.parse(data)
    } catch {
      this.opts.onError?.(new Error(`收到无法解析的帧：${String(data).slice(0, 200)}`))
      return
    }

    switch (classify(frame)) {
      case 'response': {
        const f = frame as { id: string; result?: unknown; error?: ProtocolError }
        const pending = this.pending.get(f.id)
        if (!pending) {
          // 迟到的响应（已经超时了）或者 id 对不上。丢掉即可，不必惊动调用方。
          return
        }
        clearTimeout(pending.timer)
        this.pending.delete(f.id)
        if (f.error) {
          pending.reject(
            new PluginRequestError(f.error.code, f.error.message, pending.method),
          )
        } else {
          pending.resolve(f.result)
        }
        return
      }
      case 'request': {
        const f = frame as { id: string; method: string; params?: unknown }
        // **刻意不 await**：见模块头的说明。响应由 dispatch 自己写回。
        void this.dispatch(f.id, f.method, f.params)
        return
      }
      case 'notification': {
        const f = frame as { method: string; params?: unknown }
        if (this.opts.handleNotification) {
          this.opts.handleNotification(f.method, f.params)
          return
        }
        // 没实现通知处理：别静默吞掉 —— 多半意味着协议版本对不上，
        // 而那种事越早知道越好。
        this.opts.onError?.(
          new Error(`收到意料之外的通知帧：${JSON.stringify(frame).slice(0, 200)}`),
        )
        return
      }
    }
  }

  private async dispatch(id: string, method: string, params: unknown): Promise<void> {
    let result: unknown
    let error: ProtocolError | undefined

    try {
      result = await this.opts.handleRequest(method, params)
      if (result === undefined) {
        error = { code: 'UNKNOWN_METHOD', message: `插件不支持方法 \`${method}\`` }
      }
    } catch (e) {
      // 处理器自己炸了。这是**协议层**错误（系统日志里能看到），
      // 不是给模型看的业务失败 —— 业务失败由处理器返回，而不是抛出来。
      error = { code: 'PLUGIN_INTERNAL', message: messageOf(e) }
    }

    if (error) {
      this.sendRaw(JSON.stringify({ id, error }))
    } else {
      this.sendRaw(JSON.stringify({ id, result }))
    }
  }

  private handleTermination(socket: WebSocket, code: number, reason: string): void {
    // 这条连接已经被换掉了（比如 `stop()` 之后又 `connect()`）——它的结束与我们无关
    if (this.socket !== socket) return

    const wasReady = this.ready
    this.socket = null
    this.ready = false
    this.failPending(new Error(`连接已断开（${code}${reason ? ` ${reason}` : ''}）`))
    this.setStatus('offline', `关闭码 ${code}`)

    if (this.disposed || this.fatal) return

    // 这条连接**从来没握手成功过**就断了。
    //
    // 必须报出来：握手被拒（令牌不对 → 401、服务端没配 token → 503）和网络不可达
    // 三种情况，浏览器给的都是同一个无信息的 1006，SDK 分不出来。不报的话，用户
    // 看到的就是「插件安安静静地什么都不做，日志里一个字都没有」—— 而真相是
    // 令牌少打了一个字符。所以这里把三种可能都摆出来。
    if (!wasReady) {
      this.reportError(
        new Error(
          `连接失败（关闭码 ${code}${reason ? ` ${reason}` : ''}）：` +
            '令牌不正确、服务端未启用插件端点（未配置 PLUGIN_REGISTER_TOKEN），或服务端不可达。' +
            '将持续重试。',
        ),
      )
    }

    if (this.opts.reconnect === false) return

    switch (code) {
      case closeCode.UNAUTHORIZED:
        // 令牌不对。重连一万次也是不对，重试只会刷屏。
        this.fatal = true
        this.reportError(
          new Error(
            '鉴权失败（4401）：令牌不正确，或服务端未配置 PLUGIN_REGISTER_TOKEN。' +
              '不会自动重连 —— 换个令牌再调用 connect()。',
          ),
        )
        return

      case closeCode.PROTOCOL_ERROR:
        // 版本不符 / 消息不合法 / 名字格式不对 —— 都是确定性的
        this.fatal = true
        this.reportError(
          new Error(
            `协议错误（4400）：${reason || '服务端未说明原因'}。` +
              '不会自动重连 —— 重连不会让协议版本或名字变合法。',
          ),
        )
        return

      case closeCode.REPLACED:
        // 有另一个连接拿着同样的 (plugin_id, instance_id) 连进来了，通常是
        // 复制出来的标签页。换一个 id 重连 —— 两边就各是各的实例了。
        this.opts.onSuperseded()
        this.scheduleReconnect(0, 250)
        return

      default:
        this.scheduleReconnect()
    }
  }

  /**
   * 退避重连。指数增长 + 抖动。
   *
   * 抖动是必须的：服务端重启时所有插件会同时掉线，不加抖动它们会在同一毫秒
   * 一起回来，把刚起来的服务端再打趴一次。
   */
  private scheduleReconnect(minDelayMs = 0, maxDelayMs?: number): void {
    if (this.disposed || this.fatal || this.opts.reconnect === false) return
    if (this.retryTimer !== undefined) return

    this.attempt++
    const base = this.opts.backoffBaseMs ?? 1000
    const cap = this.opts.backoffMaxMs ?? 30_000
    const grown = minDelayMs === 0
      ? Math.min(base * 2 ** (this.attempt - 1), cap)
      : Math.min(Math.max(base * 2 ** (this.attempt - 1), minDelayMs), maxDelayMs ?? cap)

    // ±25%
    const delay = Math.round(grown * (0.75 + Math.random() * 0.5))

    this.retryTimer = setTimeout(() => {
      this.retryTimer = undefined
      this.connect()
    }, delay)
  }

  private sendRaw(text: string): void {
    const socket = this.socket
    if (!socket || socket.readyState !== OPEN) return
    try {
      socket.send(text)
    } catch {
      // 发不出去就是连接要断了，onclose 会接手
    }
  }

  private disposeSocket(reason: string): void {
    const socket = this.socket
    this.socket = null
    this.ready = false
    if (socket && (socket.readyState === OPEN || socket.readyState === 0)) {
      try {
        socket.close(closeCode.NORMAL, reason)
      } catch {
        // 已经关了
      }
    }
    this.failPending(new Error(reason))
  }

  private failPending(error: Error): void {
    for (const pending of this.pending.values()) {
      clearTimeout(pending.timer)
      pending.reject(error)
    }
    this.pending.clear()
  }

  private setStatus(status: ConnectionStatus, reason: string): void {
    this.opts.onStatusChange?.(status, reason)
  }

  private reportError(error: Error): void {
    this.opts.onError?.(error)
  }
}

/**
 * 令牌走 query 而不是 `Authorization` 头。
 *
 * 这不是偷懒：**浏览器不允许给 WebSocket 握手设置自定义头**，这是平台硬限制。
 * 服务端两种都收（头优先、query 兜底），统一走 query 才能让同一份代码在浏览器和
 * Node 里都跑。代价是令牌可能进代理日志 —— 所以服务端那边的握手日志刻意不打印 query。
 */
function withToken(url: string, token?: string): string {
  if (!token) return url
  const separator = url.includes('?') ? '&' : '?'
  return `${url}${separator}token=${encodeURIComponent(token)}`
}

function messageOf(e: unknown): string {
  if (e instanceof Error) return e.message
  return String(e)
}
