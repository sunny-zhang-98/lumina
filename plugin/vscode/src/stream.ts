import * as vscode from 'vscode'
import { askInEditor, sendDecision, type ApprovalRequest, type Decision } from './approval'

/**
 * 监听会话的 SSE 流，把 `tool_approval_required` 事件变成编辑器里的弹窗。
 *
 * 和网页那边是**同一条流、两套前端**：谁先点到，谁的决定生效。`approve_tool` 有
 * 幂等守卫（第二个请求拿到 `duplicated: true`），所以两边同时点不会写出两条结果。
 */

interface SseHandlers {
  onApproval: (req: ApprovalRequest) => void | Promise<void>
}

/** 手写 SSE 解析：Node 的 fetch 返回的是 ReadableStream，没有 EventSource。 */
export function subscribe(
  base: string,
  token: string,
  sessionId: string,
  handlers: SseHandlers,
): { close: () => void } {
  const controller = new AbortController()

  void (async () => {
    try {
      const res = await fetch(
        `${base}/api/chat/stream?session_id=${encodeURIComponent(sessionId)}`,
        {
          headers: { accept: 'text/event-stream', authorization: `Bearer ${token}` },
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

  if (event.type !== 'tool_approval_required') return

  void handlers.onApproval({
    sessionId,
    messageId: String(event.message_id ?? ''),
    toolUseId: String(event.id ?? ''),
    name: String(event.name ?? ''),
    summary: typeof event.summary === 'string' ? event.summary : undefined,
  })
}

/** 弹窗 → 回传。串行执行，避免一屏堆出好几个模态框。 */
export async function handleApprovals(
  base: string,
  token: string,
  queue: AsyncQueue<ApprovalRequest>,
): Promise<void> {
  for await (const req of queue) {
    const decision: Decision = await askInEditor(req)
    try {
      await sendDecision(base, token, req, decision)
    } catch (e) {
      void vscode.window.showErrorMessage(String(e))
    }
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
