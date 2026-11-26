import WS from 'ws'

/**
 * 把 Node 的 `ws` 包成 DOM 风格的 `WebSocket`。
 *
 * SDK 的连接层按浏览器标准写：`onopen` / `onmessage` / `onclose` / `onerror`
 * 这四个属性 + `MessageEvent` / `CloseEvent` 事件对象。`ws` 是 Node 的
 * EventEmitter 风格（`ws.on('message', (data) => …)`），形状对不上，直接塞进去会
 * 在 `socket.onmessage` 这里炸掉。这里做一层薄适配。
 *
 * 只实现 SDK 实际用到的部分：`readyState`、`send`、`close` 和四个事件属性。
 */
export function nodeWebSocket(url: string): WebSocket {
  const ws = new WS(url)

  // DOM 的 readyState：0 CONNECTING / 1 OPEN / 2 CLOSING / 3 CLOSED
  const state = { readyState: 0 as number }

  const wrap = new Proxy(ws, {
    get(target, prop) {
      if (prop === 'readyState') return state.readyState
      if (prop === 'send') {
        return (data: string): void => {
          if (target.readyState === target.OPEN) target.send(data)
        }
      }
      if (prop === 'close') {
        return (code?: number, reason?: string): void => {
          if (target.readyState <= target.OPEN) target.close(code, reason)
        }
      }
      // onopen / onmessage / onclose / onerror 是只写属性，转发映射到 ws 的事件
      const value = Reflect.get(target, prop)
      return typeof value === 'function' ? value.bind(target) : value
    },
    set(target, prop, value) {
      // DOM 风格的事件属性 → ws 的事件监听。设成 undefined/null 表示解除。
      if (prop === 'onopen') {
        target.removeAllListeners('open')
        if (value) target.on('open', () => { state.readyState = 1; value() })
        return true
      }
      if (prop === 'onmessage') {
        target.removeAllListeners('message')
        if (value) {
          target.on('message', (data: WS.RawData) => {
            value({ data: data.toString() })
          })
        }
        return true
      }
      if (prop === 'onclose') {
        target.removeAllListeners('close')
        if (value) {
          target.on('close', (code: number, reason: Buffer) => {
            state.readyState = 3
            value({ code, reason: reason.toString() })
          })
        }
        return true
      }
      if (prop === 'onerror') {
        target.removeAllListeners('error')
        if (value) {
          target.on('error', (err: Error) => value({ error: err }))
        }
        return true
      }
      return Reflect.set(target, prop, value)
    },
  })

  return wrap as unknown as WebSocket
}
