import { nextTick, reactive, type Ref } from 'vue'

/**
 * 消息列表的滚动位置管理：吸底 + 锚点恢复。
 *
 * 两个概念**互斥**，代码里必须守住这条：
 * - 吸底（`stickToBottom`）：用户贴着底部看最新内容，新内容进来就跟着走。
 * - 锚点（`restoreAnchorId`）：用户上滑看历史，重载列表后要回到原来那条。
 *
 * 什么时候用哪个：
 * - 用户手动滚动 → 贴底就开吸底，离开底部就关掉。
 * - 主动回到底部（点浮标 / 发消息 / 切会话）→ 强制吸底，并清掉锚点。
 * - 列表重载前 `captureAnchor()`：吸底开着什么都不记；关着才记锚点。
 * - 列表重载后 `restoreScroll()`：有锚点回锚点，否则按吸底决定。
 *
 * 写法同 `useChatSession`：一个 `reactive` 对象持全部状态与动作，调用方只写 `scroll.xxx`。
 */

/** 距底部多少像素以内算「在底部」。留余量，免得贴边时按钮反复闪。 */
const BOTTOM_THRESHOLD = 80

export function useChatScroll(container: Ref<HTMLElement | null>) {
  interface S {
    /** 「回到底部」浮标是否显示：用户往上翻、离底部一段距离时出现。 */
    showScrollBtn: boolean
    /** 吸底开关：默认开。用户手动上滑即关，点 ↓ 浮标再开。 */
    stickToBottom: boolean

    onScroll(): void
    scrollToBottom(force?: boolean): void
    captureAnchor(): void
    restoreScroll(): void
    scrollToMessage(messageId: string): void
  }

  const s = reactive({
    showScrollBtn: false,
    stickToBottom: true,
  } as S)

  /**
   * 程序滚动期间为真：此时的 scroll 事件不代表用户意图，不关吸底。
   *
   * 必须和「用户是否在底部」分开 —— 混在一起的话，程序自己滚到底会被当成
   * 用户意图，于是用户一上滑、下一帧又被吸回去，滚动条就废了。
   */
  let programmaticScroll = false
  /** 重载后要回到的锚点消息 id；用 id 不用像素，因为条目高度可能变。 */
  let restoreAnchorId: string | null = null
  /** 锚点消息重载前离滚动区顶部的距离（可为负：消息顶部在视口上方一点）。 */
  let restoreAnchorOffset = 0

  /** 清掉锚点（吸底与锚点互斥，吸底生效时锚点必须作废）。 */
  function clearAnchor(): void {
    restoreAnchorId = null
    restoreAnchorOffset = 0
  }

  /** 滚动时判一次：离开底部就给浮标，并关闭吸底（程序滚动不算）。 */
  s.onScroll = function (): void {
    const el = container.value
    if (!el) return
    const distance = el.scrollHeight - el.scrollTop - el.clientHeight
    const atBottom = distance <= BOTTOM_THRESHOLD
    s.showScrollBtn = !atBottom
    if (programmaticScroll) return
    s.stickToBottom = atBottom
  }

  /**
   * 滚到底部。
   *
   * `force` 为真时无视吸底开关并把它打开，同时清掉锚点 —— 用于用户明确要看
   * 新内容的场合（发消息、点 ↓ 浮标、切会话）。否则吸底关着就什么都不做：
   * 用户正在看历史，不该被拽回去。
   */
  s.scrollToBottom = function (force = false): void {
    if (!force && !s.stickToBottom) return
    if (force) {
      s.stickToBottom = true
      clearAnchor()
    }
    programmaticScroll = true
    nextTick(() => {
      const el = container.value
      if (!el) {
        programmaticScroll = false
        return
      }
      el.scrollTop = el.scrollHeight
      // 再补一帧：首次渲染时布局还没定型（字体、卡片高度、flex 高度），
      // 只滚一次会滚到「当时」的底部，内容随后撑高就又留在上面了。
      requestAnimationFrame(() => {
        const cur = container.value
        if (cur) cur.scrollTop = cur.scrollHeight
        programmaticScroll = false
        s.onScroll()
      })
    })
  }

  /** 重载前记下落点：视口顶部那条消息 + 它离滚动区顶部的距离。 */
  s.captureAnchor = function (): void {
    // 吸底和锚点互斥：正贴着底看最新消息时别记锚点，重载后继续贴底。
    if (s.stickToBottom) {
      clearAnchor()
      return
    }
    const el = container.value
    if (!el) return
    const top = el.getBoundingClientRect().top
    const nodes = el.querySelectorAll<HTMLElement>('[data-message-id]')
    for (const node of nodes) {
      // 完全在视口上方的跳过；第一条下沿越过容器顶部的就是「正看着的那条」。
      if (node.getBoundingClientRect().bottom > top + 1) {
        restoreAnchorId = node.dataset.messageId ?? null
        restoreAnchorOffset = node.getBoundingClientRect().top - top
        return
      }
    }
    clearAnchor()
  }

  /**
   * 重载后恢复现场：有锚点就回到它原来的位置，否则按吸底开关决定。
   *
   * 两帧：`nextTick` 后 DOM 有了，但高度还没定（字体 / 卡片 / flex 撑开），
   * 所以再补一帧才量得准。
   */
  s.restoreScroll = function (): void {
    const anchorId = restoreAnchorId
    const anchorOffset = restoreAnchorOffset
    clearAnchor()
    programmaticScroll = true
    nextTick(() => {
      requestAnimationFrame(() => {
        const el = container.value
        if (!el) {
          programmaticScroll = false
          return
        }
        if (anchorId) {
          const node = el.querySelector<HTMLElement>(`[data-message-id="${anchorId}"]`)
          if (node) {
            // 把这条消息调回重载前离滚动区顶部的距离，而不是顶到最上。
            const cur = node.getBoundingClientRect().top - el.getBoundingClientRect().top
            el.scrollTop += cur - anchorOffset
            programmaticScroll = false
            s.onScroll()
            return
          }
        }
        // 锚点没了（比如「只看未排除」把它滤掉了）→ 退回吸底逻辑
        if (s.stickToBottom) el.scrollTop = el.scrollHeight
        programmaticScroll = false
        s.onScroll()
      })
    })
  }

  /**
   * 滚到某条消息（右侧目录点了它）。
   *
   * 这是用户主动跳转，所以要关掉吸底 —— 否则用户在看别处时，一有新内容
   * 又被拽回底部，等于白跳。
   */
  s.scrollToMessage = function (messageId: string): void {
    s.stickToBottom = false
    clearAnchor()
    nextTick(() => {
      const el = container.value?.querySelector<HTMLElement>(
        `[data-message-id="${messageId}"]`,
      )
      el?.scrollIntoView({ behavior: 'smooth', block: 'start' })
    })
  }

  return s
}
