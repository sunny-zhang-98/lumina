/**
 * 工具审批：预览块 / 待审批定位 / 批准与拒绝。
 *
 * 从 `ChatView` 抽出来的一块。这里只管「把请求发出去」与「先标执行中」，
 * 真正的状态更新由 reducer 收 `tool_result` 时完成。
 */
import { computed, ref, type Ref } from 'vue'
import { approveTool, fetchToolPreview, type Message, type ToolUseBlock } from '@/api/chat'
import type { ChatSessions } from '@/api/chatSessions'
import { muteSound } from '@/utils/sound'

export interface UseToolApprovalDeps {
  sessionId: () => string | null
  /** 已落库的消息（预览补问只扫这份，流式的那份不带历史）。 */
  messages: () => Message[]
  /** `messages` + 正在生成的那些 —— 待审批定位必须走这份。 */
  visibleMessages: () => Message[]
  sessions: ChatSessions
  /** 请求回来但本轮已不在跑 → 让输入区补流。 */
  resume: () => void
}

export function useToolApproval(deps: UseToolApprovalDeps) {
  /**
   * 全屏预览里正看着的那个 tool_use 块；`null` = 弹窗关着。
   *
   * 存的是**块本身**（响应式代理）而不是它的快照：用户在弹窗里点了批准，卡片上
   * 的状态要跟着变，弹窗里那几个按钮也得跟着消失。存快照就得手工同步两处状态。
   */
  const previewBlock: Ref<{ block: ToolUseBlock; messageId: string } | null> = ref(null)

  /** 预览弹窗实例：Esc 的层级判定在它内部（先退理由输入、再退出弹窗） */
  const previewModalRef = ref<{ onKeydown: (e: KeyboardEvent) => void } | null>(null)

  /**
   * 把当前会话里**待审批、且库里没带预览**的工具重新问一遍预览。
   *
   * 预览现在**随消息落库**，所以对新数据这是空操作。它只为**旧数据**兜底：
   * 落库之前存下的历史里没有预览字段，那种才需要重新问插件。每块各自异步、
   * 各自失败，互不影响；失败就是没有预览。
   */
  function refetchPreviews(): void {
    const sid = deps.sessionId()
    if (!sid) return
    for (const msg of deps.messages()) {
      for (const block of msg.content) {
        if (block.type !== 'tool_use' || block.approvalStatus !== 'pending') continue
        // 预览已随消息落库 → 不必再问一遍
        if (block.previewData !== undefined) continue
        void fetchToolPreview(sid, block.id).then(preview => {
          if (preview.preview_data !== undefined) block.previewData = preview.preview_data
        })
      }
    }
  }

  function openPreview(msg: Message, block: ToolUseBlock): void {
    previewBlock.value = { block, messageId: msg.id }
  }

  function closePreview(): void {
    previewBlock.value = null
  }

  /**
   * 待审批的工具调用（按出现顺序）。给 y/n 快捷键用：一轮里可能挂好几张卡，
   * 一律先答最早那张，答完再轮到下一个。
   */
  const firstPending = computed<{ toolId: string; messageId: string } | null>(() => {
    // 必须走 `visibleMessages`：正在跑的这一轮在 RunState 里，不在 `messages`，
    // 只看 `messages` 会永远找不到待审批的卡。
    for (const m of deps.visibleMessages()) {
      for (const b of m.content) {
        if (b.type === 'tool_use' && b.approvalStatus === 'pending') {
          return { toolId: b.id, messageId: m.id }
        }
      }
    }
    return null
  })

  /** 先标「执行中」再发请求：工具可能要跑很久，这段时间按钮必须消失。 */
  function markSettling(sid: string, toolUseId: string): void {
    deps.sessions.apply(sid, deps.sessions.get(sid).lastSeq, {
      type: 'tool_approval_settling',
      toolUseId,
    })
  }

  function settle(sid: string, messageId: string, toolUseId: string, allow: boolean, reason?: string): void {
    // 用户已经在跟前处理这笔审批了 —— 9 秒的提醒到此为止，且本轮不再响起来
    // （后端接着跑，下一帧还会来，光停一次压不住）。
    muteSound('alert')
    // 正在生成的那条消息在 `RunState` 里，不在 `messages.value` —— 所以不能像
    // 以前那样先 find 再改 `messages`（find 不到会直接 return，请求都发不出去）。
    // 本地状态由 reducer 收 `tool_result` 时更新，这里只负责把请求发出去。
    markSettling(sid, toolUseId)
    approveTool(sid, messageId, toolUseId, allow, reason)
      .then(res => {
        if (!res.live) deps.resume()
      })
      .catch(console.error)
  }

  function handleApprove(tool_use_id: string, messageId: string): void {
    const sid = deps.sessionId()
    if (!sid) return
    settle(sid, messageId, tool_use_id, true)
  }

  /**
   * 拒绝一次调用。与批准同一个形状，只是不带理由也能走。
   *
   * 从全屏预览里直接拒绝时走这条 —— 那里的理由输入是弹窗自己的，不复用卡片上
   * 那个（两处各有一个输入框，但状态收敛在 `approvalStatus` 上，不会打架）。
   */
  function denyTool(messageId: string, tool_use_id: string, reason?: string): void {
    const sid = deps.sessionId()
    if (!sid) return
    settle(sid, messageId, tool_use_id, false, reason)
  }

  return {
    previewBlock,
    previewModalRef,
    refetchPreviews,
    openPreview,
    closePreview,
    firstPending,
    handleApprove,
    denyTool,
  }
}
