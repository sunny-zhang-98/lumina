// 指令补全（用 `#` 触发，不再全程常驻）。
//
// 以前是「不管打什么都搜、都弹候选」，很吵。现在只看输入框第一个字：
// 以 `#` 开头才算指令模式，`#` 后面那段就是搜索词；否则一次请求都不发。
//
// 面板显示与否看两条：
//
//   1. 输入框有焦点；
//   2. 有候选内容。
//
// 两条同时成立就显示。不需要额外的「是否触发」标志 —— 有候选就意味着
// 刚才那次输入是以 `#` 开头的，否则候选早就被 `reset()` 清空了。
//
// 其余逻辑不动：Enter 选中高亮 / Ctrl+j/k 上下移动、Esc 收面板且不抢焦点。
// 选中后整框换成指令正文。

import { computed, ref } from 'vue'
import { suggestInstructions, touchInstruction, type Instruction } from '../api/instructions'

interface Options {
  /** 设置输入框原文 */
  setInput: (v: string) => void
}

const DEBOUNCE_MS = 150
/** 面板固定显示的行数（tui 风格滑动窗口） */
const WINDOW = 10
/** 单次向后端要的条数，留出滑动余量 */
const MAX_CANDIDATES = 50

export function useInstructionMode(opts: Options) {
  /** 输入框是否持有焦点。面板要显示，这是必要条件之一。 */
  const focused = ref(false)
  /** Esc 收起过一次：焦点还在、也还有候选，但用户明确让它别弹。 */
  const dismissed = ref(false)
  /** 搜索词（`#` 后面那段） */
  const query = ref('')
  const candidates = ref<Instruction[]>([])
  /** 当前高亮项下标，-1 表示无 */
  const highlight = ref(-1)
  /** 窗口起始下标：面板只渲染 [offset, offset+WINDOW) */
  const offset = ref(0)

  /** 面板实际渲染的那一段 */
  const visible = computed(() => candidates.value.slice(offset.value, offset.value + WINDOW))

  /** 高亮项在 visible 里的行号，用于面板标色 */
  const highlightRow = computed(() => highlight.value - offset.value)

  let timer: ReturnType<typeof setTimeout> | undefined
  /** 是否有请求在飞。同一时刻只允许一个，保证回来的必定是最新那次。 */
  let inflight = false
  /** 飞行期间又收到的搜索词，等当前请求回来后立刻补发。 */
  let pending: string | null = null

  const hasHighlight = computed(() => highlight.value >= 0 && highlight.value < candidates.value.length)

  /**
   * 面板是否显示：有焦点 + 有候选 + 没被 Esc 收起。
   *
   * 不需要额外的「是否用 `#` 触发」状态：候选只在以 `#` 开头时才会被赋值，
   * 不以 `#` 开头就 `reset()` 清空。所以有候选就等于在用 `#`。
   */
  const showing = computed(
    () => focused.value && !dismissed.value && candidates.value.length > 0,
  )

  /** 输入框获得焦点：恢复面板（用户又回来打字了）。 */
  function focus(): void {
    focused.value = true
    dismissed.value = false
  }

  /** 输入框失焦：面板不再显示，但搜索状态留着，回来时不用重搜。 */
  function blur(): void {
    focused.value = false
  }

  /** Esc：收起面板、不抢焦点，输入框内容一个字都不动。 */
  function dismiss(): void {
    dismissed.value = true
    highlight.value = -1
  }

  /**
   * 输入框内容变化。
   *
   * 只看第一个字：不是 `#` 开头就直接冷却，连请求都不发。
   */
  function type(text: string): void {
    // 用户又敲字了：之前 Esc 的抑制作废
    dismissed.value = false
    opts.setInput(text)

    if (!text.startsWith('#')) {
      reset()
      return
    }

    const next = text.slice(1)
    // 首个字符立即搜（敲 `#` 后马上敲字就该看到结果），之后才防抖。
    const first = query.value === '' && next !== ''
    query.value = next
    if (timer) clearTimeout(timer)
    if (first) void search(next)
    else timer = setTimeout(() => void search(next), DEBOUNCE_MS)
  }

  /**
   * 搜后端。**同一时间只有一个请求在飞**：飞行中再来的词先存到 `pending`，
   * 等上一个回来再发。
   *
   * 这样就不需要序号了 —— 既然同一时刻只有一个请求，回来的必然是最后一个，
   * 不会出现旧响应盖掉新结果。防抖挡「发得太多」，这里挡「在飞时重复发」。
   */
  async function search(q: string): Promise<void> {
    if (inflight) {
      pending = q
      return
    }
    inflight = true
    try {
      const list = await suggestInstructions(q, MAX_CANDIDATES)
      candidates.value = list
      highlight.value = list.length ? 0 : -1
      offset.value = 0
    } catch (e) {
      console.error('Failed to suggest instructions:', e)
      candidates.value = []
      highlight.value = -1
    } finally {
      inflight = false
      // 飞行期间又有新词：立刻补发，如果词没变就不重复发
      if (pending !== null && pending !== q) {
        const next = pending
        pending = null
        void search(next)
      } else {
        pending = null
      }
    }
  }

  /** 移动光标；越出窗口时整体平移窗口，光标始终留在可视区内。 */
  function move(delta: number): void {
    if (!candidates.value.length) return
    const n = candidates.value.length
    highlight.value = (highlight.value + delta + n) % n
    const h = highlight.value
    if (h < offset.value) offset.value = h
    else if (h >= offset.value + WINDOW) offset.value = h - WINDOW + 1
  }

  /** 选中当前高亮候选：正文填进输入框、退出模式、计一次使用。 */
  function pick(): void {
    if (highlight.value < 0) return
    const item = candidates.value[highlight.value]
    if (!item) return
    opts.setInput(item.content)
    reset()
    // 历史候选只填入、不计次（七节）
    if (item.id !== null && !item.from_history) {
      touchInstruction(item.id).catch(e => console.error('Failed to count use:', e))
    }
  }

  /** 发完 / 选完 / 不再触发：清掉候选与搜索词，输入框的内容由调用方决定去哪。 */
  function reset(): void {
    if (timer) clearTimeout(timer)
    pending = null
    query.value = ''
    candidates.value = []
    highlight.value = -1
    offset.value = 0
  }

  /**
   * 键盘统一入口。返回 true 表示已消费，调用方不再走普通发送/焦点逻辑。
   *
   * 消费的前提是**面板真的在显示**。面板没显示时（失焦、或 Esc 收起了，或根本没搜到）
   * 一律返回 false，键位回落到 ChatView 的常规处理 —— Enter 的发送手感因此不会变。
   */
  function handleKey(e: KeyboardEvent): boolean {
    if (!showing.value) return false
    if (e.key === 'Escape') {
      e.preventDefault()
      e.stopPropagation()
      dismiss()
      return true
    }
    if (e.ctrlKey && (e.key === 'j' || e.key === 'k')) {
      e.preventDefault()
      move(e.key === 'j' ? 1 : -1)
      return true
    }
    if (e.key === 'Enter') {
      if (e.ctrlKey) {
        // Ctrl+Enter：有高亮 → 选中；否则把整框内容发送并存为指令
        if (hasHighlight.value) {
          e.preventDefault()
          pick()
          return true
        }
        return false
      }
      if (hasHighlight.value) {
        e.preventDefault()
        pick()
        return true
      }
      // 无高亮：只收起面板，Enter 回落给 ChatView 发送整框内容。
      // 不能把 `query` 当正文发 —— 现在它只是 `#` 后面那一小段，
      // 发出去会把行内其它字全吞了。
      reset()
      return false
    }
    return false
  }

  return { focused, showing, query, candidates, visible, offset, highlight, highlightRow, hasHighlight, focus, blur, dismiss, type, pick, move, reset, handleKey }
}
