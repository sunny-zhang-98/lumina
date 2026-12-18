import * as vscode from 'vscode'

/**
 * 监听会话的 SSE 流。
 *
 * 只有一件事可做：`tool_approval_settled`（宿主卡片先点了确认/拒绝）→ 把插件
 * 这边还开着的 diff 收掉。审批本身由 `preview` 弹出来的 diff 完成 ——
 * 不再在编辑器里弹模态框，否则和 diff 重复。
 */

interface SseHandlers {
  /** 审批已被决定（宿主卡片先点了）→ 插件把这个 diff 界面收起来 */
  onSettled?: (toolUseId: string) => void
}

/** 手写 SSE 解析：Node 的 fetch 返回的是 ReadableStream，没有 EventSource。 */
export function subscribe(
  base: string,
  token: string | undefined,
  sessionId: string,
  handlers: SseHandlers,
): { close: () => void } {
  const controller = new AbortController()

  void (async () => {
    try {
      const res = await fetch(
        `${base}/api/chat/stream?session_id=${encodeURIComponent(sessionId)}`,
        {
          headers: {
            accept: 'text/event-stream',
            ...(token ? { authorization: `Bearer ${token}` } : {}),
          },
          signal: controller.signal,
        },
      )
      if (!res.ok || !res.body) return

      const reader = res.body.getReader()
      const decoder = new TextDecoder()
      let buffer = ''

      for (;;) {
        const { done, value } = await reader.read()
        if (done) break
        buffer += decoder.decode(value, { stream: true })

        // SSE 以空行分隔事件。保留最后一段不完整的，等下一个 chunk
        const chunks = buffer.split('\n\n')
        buffer = chunks.pop() ?? ''

        for (const chunk of chunks) {
          const data = chunk
            .split('\n')
            .filter((l) => l.startsWith('data:'))
            .map((l) => l.slice(5).trimStart())
            .join('')
          if (!data) continue
          dispatch(data, sessionId, handlers)
        }
      }
    } catch {
      // 流断了就是断了（abort 也走这里）；重连由用户重新发起对话时自然发生
    }
  })()

  return { close: () => controller.abort() }
}

function dispatch(raw: string, sessionId: string, handlers: SseHandlers): void {
  let event: Record<string, any>
  try {
    event = JSON.parse(raw)
  } catch {
    return
  }

  // 宿主卡片先点了确认/拒绝 → 插件把还开着的 diff 收掉
  if (event.type === 'tool_approval_settled' && event.tool_use_id) {
    void handlers.onSettled?.(String(event.tool_use_id))
  }
}

/** 最简异步队列：把并发到达的审批请求排成一条。 */
export class AsyncQueue<T> {
  private readonly items: T[] = []
  private readonly waiters: ((v: T) => void)[] = []

  push(item: T): void {
    const waiter = this.waiters.shift()
    if (waiter) waiter(item)
    else this.items.push(item)
  }

  async *[Symbol.asyncIterator](): AsyncIterator<T> {
    for (;;) {
      if (this.items.length > 0) {
        yield this.items.shift()!
        continue
      }
      yield await new Promise<T>((resolve) => this.waiters.push(resolve))
    }
  }
}
