// connection.ts + subscriptions.ts 的单测。
//
// 这两层是整套东西里最容易写错的部分（重连、去重、引用计数），所以刻意做成
// 「不碰 DOM、不碰业务」的形状 —— 用一个假 WebSocket 就能全跑完。

import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { AgentSocket } from '../connection'

class MockWebSocket {
  static CONNECTING = 0
  static OPEN = 1
  static CLOSING = 2
  static CLOSED = 3
  static instances: MockWebSocket[] = []

  readyState = MockWebSocket.CONNECTING
  sent: string[] = []
  onopen: (() => void) | null = null
  onmessage: ((ev: { data: string }) => void) | null = null
  onclose: (() => void) | null = null

  constructor(public readonly url: string) {
    MockWebSocket.instances.push(this)
  }

  send(data: string): void {
    this.sent.push(data)
  }

  close(): void {
    this.readyState = MockWebSocket.CLOSED
    this.onclose?.()
  }

  // ── 测试辅助 ──
  open(): void {
    this.readyState = MockWebSocket.OPEN
    this.onopen?.()
  }

  receive(frame: unknown): void {
    this.onmessage?.({ data: JSON.stringify(frame) })
  }

  static latest(): MockWebSocket {
    return MockWebSocket.instances[MockWebSocket.instances.length - 1]!
  }
}

function eventFrame(sessionId: string, seq: number, text: string) {
  return {
    type: 'event',
    session_id: sessionId,
    seq,
    event: { type: 'text_delta', text },
  }
}

beforeEach(() => {
  MockWebSocket.instances = []
  vi.stubGlobal('WebSocket', MockWebSocket)
  vi.useFakeTimers()
})

afterEach(() => {
  vi.useRealTimers()
  vi.unstubAllGlobals()
})

describe('AgentSocket', () => {
  it('连上之后才发得出去帧，没连上返回 false', () => {
    const socket = new AgentSocket('ws://test/api/ws')
    expect(socket.send({ type: 'ping' })).toBe(false)

    socket.connect()
    MockWebSocket.latest().open()
    expect(socket.send({ type: 'ping' })).toBe(true)
    expect(MockWebSocket.latest().sent).toEqual(['{"type":"ping"}'])
  })

  it('断线后自动重连，且状态走过 reconnecting', () => {
    const socket = new AgentSocket('ws://test/api/ws')
    const states: string[] = []
    socket.onState((s) => states.push(s))

    socket.connect()
    MockWebSocket.latest().open()
    MockWebSocket.latest().close()

    expect(states).toContain('reconnecting')
    vi.advanceTimersByTime(1000)
    expect(MockWebSocket.instances).toHaveLength(2)
  })

  it('主动 close 之后不再重连', () => {
    const socket = new AgentSocket('ws://test/api/ws')
    socket.connect()
    MockWebSocket.latest().open()
    socket.close()
    vi.advanceTimersByTime(60_000)
    expect(MockWebSocket.instances).toHaveLength(1)
  })
})
