// 多会话的状态容器：每个会话一份「正在跑的这一轮」，外加未读/审批角标。
//
// 没有网络、没有副作用 —— 就是一张表和几个增删查函数。
//
// **用 Vue 的 `reactive` 包一层**：流式时每个事件都要推进状态，如果是普通 `Map`，
// 界面根本感知不到，表现就是「流式跑完了才一次性刷出来」。让容器本身响应式，
// 各处调用方就不用自己维护 `ref` 再手动同步 —— 那是上一版出 bug 的地方。
//
// 历史消息**不在这里**：真实消息在 DB，`ChatView` 按需 load。这里只装
// 「流式过程中产生的、DB 里还没有」的那一份。

import { reactive } from 'vue'
import type { RunEvent, RunState } from '../api/sessionReducer'
import { IDLE, sessionReducer } from '../api/sessionReducer'

export interface SessionRuntime {
  /** 正在跑的这一轮；`phase === 'idle'` 表示这个会话没在跑 */
  run: RunState
  /** 上次看这个会话之后，它又推了多少个事件。侧栏角标用。 */
  unread: number
  /** 已收过的最大 seq，重连时回填给后端做补发锚点 */
  lastSeq: number
}

function fresh(): SessionRuntime {
  return { run: IDLE, unread: 0, lastSeq: 0 }
}

export class ChatSessions {
  /**
   * `reactive` 包一层 Map：`set` 会触发视图更新，读 `get` 时会建立依赖。
   *
   * 注意 `get()` 返回的 `SessionRuntime` 也必须是响应式的 —— `reactive` 的 Map
   * 对存进去的对象做的是浅层处理，这里存的对象是普通对象，读出来还是普通对象。
   * 所以下面 `apply` 里**整个替换**而不是原地改字段，靠 Map 的 `set` 触发。
   */
  private map = reactive(new Map<string, SessionRuntime>())
  private activeId: string | null = null

  /** 读，不存在就返回一个常量空对象（**不写回**，免得到处被顺手创建） */
  get(sessionId: string): SessionRuntime {
    return this.map.get(sessionId) ?? fresh()
  }

  /**
   * 喂一个事件。返回新状态（调用方拿它决定要不要滚到底、要不要发通知）。
   *
   * `seq` 用来更新补发锚点；它是**连接层**的事，不进 `RunState`。
   *
   * **整体替换 `SessionRuntime`**，不原地改字段：`reactive(new Map)` 只追踪 `set`
   * 本身，原地改对象内部的字段视图看不到。
   */
  apply(sessionId: string, seq: number, event: RunEvent): SessionRuntime {
    const prev = this.get(sessionId)
    const next: SessionRuntime = {
      run: sessionReducer(prev.run, event),
      // 不在当前看的会话上产生的动静才算未读。用 active 判断而不是「窗口是否可见」——
      // 用户在多标签页时，另一页的 active 不会变，那本来也不该算未读。
      unread: sessionId === this.activeId ? 0 : prev.unread + 1,
      lastSeq: Math.max(prev.lastSeq, seq),
    }
    this.map.set(sessionId, next)
    return next
  }

  /** 切换当前会话。切过去就把它的未读清掉。 */
  setActive(sessionId: string | null): void {
    this.activeId = sessionId
    if (!sessionId) return
    const rt = this.map.get(sessionId)
    // 同样要整体替换，原地改 `unread` 视图不会更新
    if (rt) this.map.set(sessionId, { ...rt, unread: 0 })
  }

  get active(): string | null {
    return this.activeId
  }

  /** 某个会话这一轮结束、已经并进消息列表之后调用，把运行时状态收干净 */
  clearRun(sessionId: string): void {
    const rt = this.map.get(sessionId)
    if (!rt) return
    this.map.set(sessionId, { ...rt, run: IDLE })
  }

  /** 侧栏要的：每个会话的角标数字 + 是否在等审批 */
  badges(): Map<string, { unread: number; awaitingApproval: boolean }> {
    const out = new Map<string, { unread: number; awaitingApproval: boolean }>()
    for (const [id, rt] of this.map) {
      if (rt.unread === 0 && rt.run.pendingApprovals.length === 0) continue
      out.set(id, {
        unread: rt.unread,
        awaitingApproval: rt.run.pendingApprovals.length > 0,
      })
    }
    return out
  }

  /** 所有在等审批的 (sessionId, toolUseId)。跨会话收件箱用。 */
  pendingApprovals(): { sessionId: string; toolUseId: string }[] {
    const out: { sessionId: string; toolUseId: string }[] = []
    for (const [sessionId, rt] of this.map) {
      for (const toolUseId of rt.run.pendingApprovals) out.push({ sessionId, toolUseId })
    }
    return out
  }
}
