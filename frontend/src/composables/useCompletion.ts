// 输入框补全：一套状态机，多个数据源；支持「命令 + 槽位」。
//
//   1. 输入框第一个字符 → 命中某个 Provider 的引导符 → 进入该 Provider；
//   2. Provider 给候选（槽）；选中后 Provider 自己决定：
//        - 进下一个槽（pushLayer，等用户填参数）
//        - 就绪（READY，等 Enter 执行）
//        - 结束补全会话（return true）
//   3. 键盘只有一处：↑↓ / Ctrl+j/k 移动，Enter 选中，Esc 回退一层/收起。
//
// 「提示栏」是给**还没选候选**的槽用的（如 `>` 场景跳转：进入槽后还没选节点）。
// 槽可以带 `prompt`，`type()` 时用 `line` 里的内容调用 `validate` 给出提示 / 错误。
// 槽可以带 `onCommit`：READY 态下在输入框里按 Enter 直接提交（工具快速执行路径）。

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
  /** 加载候选。空查询 = 展示全量（Provider 自己决定）。省略 = 本层无候选（纯填空）。 */
  load?(q: string): Promise<Candidate[]> | Candidate[]
  /** 选中一条。返回 true = 补全会话结束（关闭面板） */
  onPick(item: Candidate): Promise<boolean> | boolean
  /**
   * 从整行里取出「参数部分」，用于 `load(q)` 的筛选。
   * 省略 = 用整行去掉引导符的剩余（`/` 菜单那种）。
   * 填空 + 候选的槽（`/switch_mode aa`）要给出来：参数是 `aa` 而不是
   * `switch_mode aa` —— 否则筛选永远匹配不上。
   */
  paramQuery?(line: string): string
  /** 校验用户当前输入。返回非空串 = 文本非法（提示栏变红）。 */
  validate?(line: string): string | null
  /** 该层就绪后在输入框按 Enter 执行（工具快速执行路径）。返回 true = 消费掉。 */
  onCommit?(line: string): Promise<boolean> | boolean
  /** 就绪后提示栏文案（如「Enter 执行」）。 */
  commitHint?: string
  /** 提示栏文案（该层正在等用户输入时显示）。可传函数，按整行动态给文案。 */
  prompt?: string | ((line: string) => string)
}

export interface CompletionProvider {
  /** 引导符，只看输入框第一位。全角由状态机归一。 */
  trigger: string
  /** 由 query 建出第一层 */
  layer(q: string): CompletionLayer
  /** Esc / 结束时清理自己的副作用（可选） */
  reset?(): void
}

/** `useCompletion` 的可选外部回调。 */
export interface CompletionHooks {
  /** 状态机把整行改写了（如 Esc 弹层），需要同步回输入框。 */
  onLine?(line: string): void
}

const DEBOUNCE_MS = 150
/** 面板固定显示的行数（tui 风格滑动窗口） */
const WINDOW = 10

export function useCompletion(hooks?: CompletionHooks) {
  const providers = new Map<string, CompletionProvider>()

  /** 当前 Provider；null = 无补全会话 */
  const active = ref<CompletionProvider | null>(null)
  /** 层栈。层内字段在 `top` 里。 */
  const stack = ref<CompletionLayer[]>([])
  /** 引导符（`/` `>` `#` `:`），用于还原整行。 */
  const lead = ref('')
  /** 当前层之后的整行文本（含引导符）。 */
  const line = ref('')
  const query = ref('')
  const items = ref<Candidate[]>([])
  const highlight = ref(-1)
  const offset = ref(0)
  const loading = ref(false)
  const focused = ref(false)
  const dismissed = ref(false)

  /** 栈顶层的 key，供模板做路径标题 / 条件渲染 */
  const path = computed(() => stack.value.map(l => l.key))
  const top = computed(() => stack.value[stack.value.length - 1] ?? null)

  const visible = computed(() => items.value.slice(offset.value, offset.value + WINDOW))
  const highlightRow = computed(() => highlight.value - offset.value)
  const hasHighlight = computed(
    () => highlight.value >= 0 && highlight.value < items.value.length,
  )

  /** 是否处于「纯填空」槽：有提示栏且有输入但没有候选来源。 */
  const filling = computed(() => !top.value?.load)

  /**
   * 面板是否显示：有焦点 + 有会话 + 没被 Esc 收起。
   *
   * 不看有没有候选 —— 没匹配时也要弹出来，显示「没有匹配项」占位，
   * 让用户知道引导符生效了、只是没搜到。
   *
   * 纯填空题（没有候选来源的槽）例外：不弹列表，只显示提示栏。
   */
  const showing = computed(
    () =>
      focused.value &&
      !dismissed.value &&
      active.value !== null &&
      (!filling.value || items.value.length > 0),
  )

  /** 提示栏：栈顶层有 prompt 时返回（函数形式按当前整行求值），否则 null。 */
  const prompt = computed(() => {
    const p = top.value?.prompt
    if (!p) return null
    return typeof p === 'function' ? p(line.value) : p
  })

  /** 提示栏校验结果：非空串 = 当前输入非法。 */
  const invalid = computed(() => {
    const t = top.value
    if (!t?.validate) return null
    return t.validate(line.value)
  })

  /** 提示栏文本：有错误显示错误，否则提示语。 */
  const promptText = computed(() => {
    if (!prompt.value) return null
    return invalid.value || prompt.value
  })

  /** 该层是否可提交（就绪态）。 */
  const canCommit = computed(() => !!top.value?.onCommit)

  /** 提示栏配色/状态：有错时给红色。 */
  const promptError = computed(() => !!invalid.value)

  let timer: ReturnType<typeof setTimeout> | undefined
  let inflight = false
  let pending: string | null = null
  /** 请求序号：清空 / 换 Provider 后在飞的旧响应直接丢弃。 */
  let epoch = 0

  /** 注册一个 Provider。`#` `:` `/` `>` 各一个。 */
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
    lead.value = ''
    line.value = ''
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
    lead.value = first
    line.value = text
    const q = text.slice(1)
    // 填空槽进行中：不动栈（否则每次打字都会被重置回菜单层），但要把参数
    // 喂给 `load` 做筛选 —— 否则 `/switch_mode aa` 敲什么都筛不出来。
    if (top.value?.onCommit) {
      const pq = top.value.paramQuery ? top.value.paramQuery(text) : q
      query.value = pq
      if (top.value.load) scheduleSearch(pq)
      return
    }
    // 换 Provider 才重建栈；同一个 Provider 只是改搜索词
    if (active.value !== provider) {
      reset()
      lead.value = first
      line.value = text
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
    if (ch === '》') return '>'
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
    const layer = top.value
    if (!layer) return
    if (!layer.load) {
      items.value = []
      highlight.value = -1
      offset.value = 0
      return
    }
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
    // 纯填空题：不弹候选，只显示提示栏（该层没有 `load`）。
    if (layer.onCommit && !layer.load) return
    void search(q)
  }

  /** 弹出一层。栈空则关闭整个会话。返回 true = 已消费。 */
  function popLayer(): boolean {
    if (stack.value.length <= 1) return false
    stack.value = stack.value.slice(0, -1)
    // 回到上一层（如 `/` 菜单）：整行回退到只有引导符，候选重新按空查询拉
    line.value = lead.value
    query.value = ''
    hooks?.onLine?.(line.value)
    void search('')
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
    const layer = top.value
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
   *
   * 填空题（`filling`）虽然不弹候选列表，但键盘仍归这里：Esc 退一层、
   * Enter 提交参数。所以用 `active && !dismissed` 而不是 `showing` 作为门槛。
   */
  function handleKey(e: KeyboardEvent): boolean {
    if (!focused.value || dismissed.value || active.value === null) return false
    if (e.key === 'Escape') {
      e.preventDefault()
      e.stopPropagation()
      if (popLayer()) return true
      dismiss()
      return true
    }
    if (e.ctrlKey && (e.key === 'j' || e.key === 'k')) {
      if (!showing.value) return false
      e.preventDefault()
      move(e.key === 'j' ? 1 : -1)
      return true
    }
    if (e.key === 'Enter') {
      // 有候选且高亮着：选它（候选选中优先于手打提交）。
      if (hasHighlight.value) {
        e.preventDefault()
        void pick()
        return true
      }
      // 没有候选：整行内容交给槽的 onCommit（填空题手打）。
      const t = top.value
      if (t?.onCommit) {
        if (t.validate && t.validate(line.value)) {
          // 非法输入：不执行，但也不回落成发送 —— 提示栏会显示错误。
          e.preventDefault()
          return true
        }
        e.preventDefault()
        void (async () => {
          const ok = await t.onCommit!(line.value)
          if (ok) {
            reset()
            hooks?.onLine?.('')
          }
        })()
        return true
      }
      // 无匹配也无提交：不起作用，Enter 回落给发送。
      reset()
      return false
    }
    return false
  }

  return {
    // 注册
    register,
    // 状态（模板用）
    showing, focused, loading, path, top,
    visible, items, highlight, highlightRow, hasHighlight, offset,
    filling, prompt, promptText, promptError, invalid, canCommit,
    // 动作
    focus, blur, dismiss, reset, type, move, pick, pickIndex,
    pushLayer, popLayer, handleKey,
  }
}
