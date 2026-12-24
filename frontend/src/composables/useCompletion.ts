// 输入框补全：一套状态机，多个数据源。
//
// 以前 `#`（指令）和 `:` `/`（工具 / 固定项）各有一套状态机 + 各有一个面板，
// 键盘分发在 ChatView 里写了两遍。现在合成一套：
//
//   1. 输入框第一个字符 → 命中某个 Provider 的引导符 → 进入该 Provider；
//   2. Provider 给候选；选中后由 Provider 自己决定「填回输入框」还是「开表单」；
//   3. 键盘只有一处：↑↓ / Ctrl+j/k 移动，Enter 选中，Esc 收起。
//
// 多级补全：Provider 可以 `push` 一层新的（`load` 返回的层），栈顶即当前层；
// Esc 弹栈，栈空则关闭。本文件的 `pushLayer` 就是那个入口。

import { computed, ref } from 'vue'

/** 一条候选。`id` 用于去重 / key，`label` 是主文本，`sub` 是次文本。 */
export interface Candidate {
  id: string
  label: string
  sub?: string
  /** 右上角标签，如「已存」「常用」 */
  tag?: string
  /** 右侧计数，如 ×3 */
  count?: number
  /** 右侧附注（如指令的 note） */
  note?: string
  /** Provider 私有的原始对象，onPick 里读 */
  raw: unknown
  /** Provider 私有的高阶信息，如 mode_id */
  value?: string
}

/**
 * 一层补全的候选来源。`load` 返回本层候选；`onPick` 决定选中后做什么。
 * 需要多级补全的 Provider 在 `onPick` 里调 `push`。
 */
export interface CompletionLayer {
  /** 本层标识，用于 key 与栈路径展示 */
  key: string
  /** 加载候选。空查询 = 展示全量（Provider 自己决定） */
  load(q: string): Promise<Candidate[]> | Candidate[]
  /** 选中一条。返回 true = 补全会话结束（关闭面板） */
  onPick(item: Candidate): Promise<boolean> | boolean
}

export interface CompletionProvider {
  /** 引导符，只看输入框第一位。全角由状态机归一。 */
  trigger: string
  /** 由 query 建出第一层 */
  layer(q: string): CompletionLayer
  /** Esc / 结束时清理自己的副作用（可选） */
  reset?(): void
}

const DEBOUNCE_MS = 150
/** 面板固定显示的行数（tui 风格滑动窗口） */
const WINDOW = 10

export function useCompletion() {
  const providers = new Map<string, CompletionProvider>()

  /** 当前 Provider；null = 无补全会话 */
  const active = ref<CompletionProvider | null>(null)
  /** 层栈。层内字段在 `top` 里。 */
  const stack = ref<CompletionLayer[]>([])
  const query = ref('')
  const items = ref<Candidate[]>([])
  const highlight = ref(-1)
  const offset = ref(0)
  const loading = ref(false)
  const focused = ref(false)
  const dismissed = ref(false)

  /** 栈顶层的 key，供模板做路径标题 / 条件渲染 */
  const path = computed(() => stack.value.map(l => l.key))

  const visible = computed(() => items.value.slice(offset.value, offset.value + WINDOW))
  const highlightRow = computed(() => highlight.value - offset.value)
  const hasHighlight = computed(
    () => highlight.value >= 0 && highlight.value < items.value.length,
  )

  /**
   * 面板是否显示：有焦点 + 有会话 + 没被 Esc 收起。
   *
   * 不看有没有候选 —— 没匹配时也要弹出来，显示「没有匹配项」占位，
   * 让用户知道引导符生效了、只是没搜到。
   */
  const showing = computed(
    () => focused.value && !dismissed.value && active.value !== null,
  )

  let timer: ReturnType<typeof setTimeout> | undefined
  let inflight = false
  let pending: string | null = null
  /** 请求序号：清空 / 换 Provider 后在飞的旧响应直接丢弃。 */
  let epoch = 0

  /** 注册一个 Provider。`#` `:` `/` 各一个。 */
  function register(p: CompletionProvider): void {
    providers.set(p.trigger, p)
  }

  function focus(): void {
    focused.value = true
    dismissed.value = false
  }

  function blur(): void {
    focused.value = false
  }

  /** 彻底关闭会话：清空候选、栈、调用 Provider 的 reset。 */
  function reset(): void {
    if (timer) clearTimeout(timer)
    pending = null
    inflight = false
    epoch++
    active.value?.reset?.()
    active.value = null
    stack.value = []
    query.value = ''
    items.value = []
    highlight.value = -1
    offset.value = 0
    loading.value = false
  }

  /** Esc：收起面板，输入框内容不动。 */
  function dismiss(): void {
    dismissed.value = true
    reset()
  }

  /**
   * 输入框内容变化。只看第一位：命中引导符就进入对应 Provider，
   * 否则关闭会话。Provider 自己判断「本次是不是自己触发」。
   */
  function type(text: string): void {
    if (dismissed.value) dismissed.value = false
    // 全角归一：中文输入法下 `：` `＃`。只消第一位，后面的算正文。
    const first = normalizeFirst(text[0] ?? '')
    const provider = providers.get(first)
    if (!provider) {
      if (active.value !== null) reset()
      return
    }
    const q = text.slice(1)
    // 换 Provider 才重建栈；同一个 Provider 只是改搜索词
    if (active.value !== provider) {
      reset()
      active.value = provider
      stack.value = [provider.layer(q)]
    } else if (stack.value.length === 0) {
      stack.value = [provider.layer(q)]
    }
    query.value = q
    scheduleSearch(q)
  }

  function normalizeFirst(ch: string): string {
    if (ch === '：') return ':'
    if (ch === '＃') return '#'
    if (ch === '／') return '/'
    return ch
  }

  /** 首字符立即搜，之后防抖。 */
  function scheduleSearch(q: string): void {
    if (timer) clearTimeout(timer)
    const first = items.value.length === 0
    if (first) void search(q)
    else timer = setTimeout(() => void search(q), DEBOUNCE_MS)
  }

  async function search(q: string): Promise<void> {
    const layer = stack.value[stack.value.length - 1]
    if (!layer) return
    if (inflight) {
      pending = q
      return
    }
    inflight = true
    const myEpoch = epoch
    loading.value = true
    try {
      const list = await layer.load(q)
      if (myEpoch !== epoch) return
      items.value = list
      highlight.value = list.length ? 0 : -1
      offset.value = 0
    } catch (e) {
      if (myEpoch !== epoch) return
      console.error('Completion load failed:', e)
      items.value = []
      highlight.value = -1
    } finally {
      loading.value = false
      inflight = false
      if (myEpoch !== epoch) return
      if (pending !== null && pending !== q) {
        const next = pending
        pending = null
        void search(next)
      } else {
        pending = null
      }
    }
  }

  /** 压入一层新的候选（Provider 在 onPick 里调，实现二级补全）。 */
  function pushLayer(layer: CompletionLayer, q = ''): void {
    stack.value = [...stack.value, layer]
    query.value = q
    items.value = []
    highlight.value = -1
    offset.value = 0
    void search(q)
  }

  /** 弹出一层。栈空则关闭整个会话。返回 true = 已消费。 */
  function popLayer(): boolean {
    if (stack.value.length <= 1) return false
    stack.value = stack.value.slice(0, -1)
    const q = query.value
    void search(q)
    return true
  }

  /** 移动高亮；越出窗口则整体平移窗口。 */
  function move(delta: number): void {
    const n = items.value.length
    if (!n) return
    highlight.value = (highlight.value + delta + n) % n
    const h = highlight.value
    if (h < offset.value) offset.value = h
    else if (h >= offset.value + WINDOW) offset.value = h - WINDOW + 1
  }

  /** 选中第 index 条。 */
  async function pickIndex(index: number): Promise<void> {
    const item = items.value[index]
    const layer = stack.value[stack.value.length - 1]
    if (!item || !layer) return
    highlight.value = index
    const done = await layer.onPick(item)
    if (done) reset()
  }

  /** 选中当前高亮项。 */
  function pick(): Promise<void> {
    return pickIndex(highlight.value)
  }

  /**
   * 键盘统一入口。返回 true = 已消费，调用方不再走发送 / 焦点逻辑。
   * 面板没显示就一律放行，Enter 的发送手感因此不变。
   */
  function handleKey(e: KeyboardEvent): boolean {
    if (!showing.value) return false
    if (e.key === 'Escape') {
      e.preventDefault()
      e.stopPropagation()
      if (popLayer()) return true
      dismiss()
      return true
    }
    if (e.ctrlKey && (e.key === 'j' || e.key === 'k')) {
      e.preventDefault()
      move(e.key === 'j' ? 1 : -1)
      return true
    }
    if (e.key === 'Enter') {
      if (!hasHighlight.value) {
        // 无匹配：不起作用，Enter 回落给 ChatView 发送整框内容。
        // 这种情况下面板本来就不该显示（`showing` 要求 items 非空），
        // 这里是竞态兜底 —— 上一次查询的结果还在、当前 query 已经没匹配了。
        reset()
        return false
      }
      e.preventDefault()
      void pick()
      return true
    }
    return false
  }

  return {
    // 注册
    register,
    // 状态（模板用）
    showing, focused, loading, path,
    visible, items, highlight, highlightRow, hasHighlight, offset,
    // 动作
    focus, blur, dismiss, reset, type, move, pick, pickIndex,
    pushLayer, popLayer, handleKey,
  }
}
