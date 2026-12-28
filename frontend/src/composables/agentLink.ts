/**
 * WS 连接 + 帧转发 + 「一轮结束 / 该注意了 / 孤儿工具结果」的处理。
 *
 * 从 `ChatView` 抽出来的：连接是**连接级**的东西（一条 WS 收所有会话的帧），
 * 不是会话状态，所以不进 `stores/session.ts`（store 换会话要整份替换，连接不能
 * 跟着被清掉）；但它要用 store 的 `chatSessions` / `id` / `select`，
 * 所以做成模块级单例（`stores/flow.ts` 用 Pinia store，写法一致）。
 *
 * 职责只有三件：
 * - 建连、连一次（`connect()` 内部幂等，重连它自己管）
 * - `onFrame` 把连接级帧**原样**转发到 `bus`（唯一的「线上格式 → 业务事件」点）
 * - 订阅 `bus` 上那两条自带业务含义的事件（新消息 / 插件上下线）
 *
 * `sop_changed` 不在这里订阅：它只跟 SOP 编辑器有关，由 `useSopDraft` 自己按
 * 作用域订阅 / 退订。
 */
import { bus } from '@/api/bus'
import { AgentSocket } from '@/api/socket/connection'
import { agentEvents } from '@/api/socket/agentEvents'
import { useChatSession } from '@/stores/session'
import { playSound, unmuteSound } from '@/utils/sound'

let socket: AgentSocket | null = null
let onUserMessage: ((f: { session_id: string; message: unknown }) => void) | null = null
let onPluginStatus: (() => void) | null = null

export function startAgentLink(): void {
  if (socket) return

  const session = useChatSession()
  const chatSessions = session.chatSessions
  socket = new AgentSocket()

  agentEvents({
    socket,
    sessions: chatSessions,
    onRunEnd(sid) {
      // 一轮结束 → 解除审批铃声的封锁，下一轮的 alert 照常响
      unmuteSound('alert')
      // 只在「本标签页正在看的那个会话」响。多开标签页时每个页面都收得到同一条
      // WS 事件，不过滤就会一片齐鸣 —— 而用户只关心眼前这一个。
      if (sid === session.id) {
        // 报错也走这里（`done` / `error` 都算结束）。出错时**不**响「完成音」：
        // 那一下等于告诉用户「好了」，而实际什么都没拿到。
        if (!chatSessions.get(sid).run.error) playSound('done')
      }
      // 结束后重新读库：落库的是真相，本地攒的那份只是过程。
      // 注意顺序 —— 先 reload 再 clearRun，否则界面会先闪一下空白再填上。
      if (sid === session.id) void session.select(sid)
      // 出错时**不能 clearRun**：`run.error` 就是界面上那条错误提示 (`runError`)
      // 的唯一来源。清掉等于刚显示就被抹掉，用户什么都看不到。判 `error` 不判
      // `phase`：`error` 之后紧跟着的 `done` 事件也已经无条件保留了 error。
      if (chatSessions.get(sid).run.error) return
      chatSessions.clearRun(sid)
    },
    onAttention(sid) {
      // 同 `onRunEnd`：本标签页没在看这个会话就不响，否则所有页面一起响。
      if (sid !== session.id) return
      // 有工具等着点头才响。别的情况音效已经由 `onRunEnd` 覆盖。
      if (chatSessions.get(sid).run.pendingApprovals.length > 0) playSound('alert')
    },
    /**
     * 刷新过页面：`run` 是空的，`tool_result` 在 `run.blocks` 里找不到属主，
     * 而界面画的卡片来自 `messages`（读库来的）—— reducer 碰不到它。
     *
     * 这里直接把那张卡翻面。结果本身已经落库，缺的只是「卡片该更新」这个动作。
     */
    onOrphanToolResult(sid, toolUseId, isError) {
      if (sid !== session.id) return
      for (const m of session.messages) {
        for (const b of m.content) {
          if (b.type === 'tool_use' && b.id === toolUseId) {
            b.approvalStatus = isError ? 'denied' : 'approved'
          }
        }
      }
    },
  })

  // 连一次，整页共用。`connect()` 内部是幂等的，重连也由它自己管。
  socket.connect()

  // ── WS 帧 → 总线的唯一转换点 ──────────────────────────────────────────────
  //
  // 所有连接级帧在这里**原样转发**到 `bus`，谁也不在这里写业务逻辑：以前每个
  // 事件都要抄一遍 `if (frame.type !== 'xxx') return`，再加事件就得再抄一遍。
  //
  // `event` / `pong` / `error` 不走总线：
  // - `event` 归 `agentEvents` 按会话归约，顺序（`seq`）必须严格，进总线会乱序；
  // - `pong` 是连接层心跳，`error` 是连接内错误，都在 `connection.ts` 里处理。
  socket.onFrame((frame) => {
    switch (frame.type) {
      case 'plugin_status':
        bus.emit('plugin_status', frame.event)
        break
      case 'user_message':
        bus.emit('user_message', { session_id: frame.session_id, message: frame.message })
        break
      case 'flow_state':
        bus.emit('flow_state', { session_id: frame.session_id, state: frame.state })
        break
      case 'sop_changed':
        bus.emit('sop_changed', frame.notice)
        break
      default:
        break
    }
  })

  // 后端以 user 身份落了新消息（典型是流程发的指令）→ 重拉会话。
  // 自己打字发消息时前端已乐观插入，这里按「当前会话 + 非流式」才拉，
  // 避免和正在跑的一轮抢消息列表。
  onUserMessage = f => {
    if (f.session_id !== session.id) return
    if (session.isStreaming) return
    void session.select(session.id)
  }
  bus.on('user_message', onUserMessage)

  // 插件上下线是连接级推送 → 重拉工具表。插件一断线，后端就把它的工具从注册表
  // 摘掉，可前端手里的 `allTools` 还是旧的 —— 「当前模式有工具离线」的提示因此
  // 永远不会亮。这里把它接到推送上来。
  onPluginStatus = () => { void session.refreshTools() }
  bus.on('plugin_status', onPluginStatus)
}

/** 退订 + 关连接（页面卸载时调）。再 `start` 会重新建一条。 */
export function stopAgentLink(): void {
  if (onUserMessage) bus.off('user_message', onUserMessage)
  if (onPluginStatus) bus.off('plugin_status', onPluginStatus)
  onUserMessage = null
  onPluginStatus = null
  socket?.close()
  socket = null
}
