// 输入框补全：**命令前缀 + 层栈**。
//
//   1. 整行开头匹配「命令前缀」（字面量，可多字符：`/` `:` `#` `>` `>>` `>|`），
//      **最长前缀优先**。匹配不到 → 不在补全会话里。
//   2. 命令决定第一层「槽」；槽给候选，选中后可以 push 下一层，或结束会话。
//   3. 状态机只认「当前命令 + 参数字」：
//        - 命令换了 → 重建栈（`>` 和 `>>` 是两个命令，切换天然重建）
//        - 命令没变 → 只是改参数字，槽栈不动
//      命令内部**没有「语义变体」概念**，也不需要在状态机里判引导符长度。
//   4. 槽的所有钩子（`load` / `prompt` / `validate` / `onCommit`）拿到的都是
//      **参数字**（去掉命令前缀后的正文），不需要各自从整行里切。
//   5. 键盘只有一处：↑↓ / Ctrl+j/k 移动，Enter 选中或提交，Esc 退一层或收起。

import { computed, ref, type Component } from 'vue'

/** 一条候选。`id` 用于去重 / key，`label` 是主文本，`sub` 是次文本。 */
export interface Candidate {
  id: string
  label: string
  sub?: string
  /**
   * 自定义渲染：给了它就整行交给这个组件（`CompletionPanel` 不再画
   * `label`/`sub`/`meta`）。组件只管内容，选中态高亮与点击仍由面板负责，
   * 所以不要在里面自己绑 click。
   */
  render?: Component
  /** 传给 `render` 组件的 props。 */
  renderProps?: Record<string, unknown>
  /** 右上角标签，如「已存」「常用」 */
  tag?: string
  /** 右侧计数，如 ×3 */
  count?: number
  /** 右侧附注（如指令的 note） */
  note?: string
  /** 命令私有的原始对象，onPick 里读 */
  raw: unknown
  /** 命令私有的高阶信息，如 mode_id */
  value?: string
}

/**
 * 一层补全槽。`load` 给候选；`onPick` 决定选中后做什么。
 * 需要多级补全的命令在 `onPick` 里调 `pushLayer`。
 *
 * 所有钩子的入参都是**参数字**（整行去掉命令前缀），不是整行。
 */
export interface CompletionLayer {
  /** 本层标识，用于 key 与栈路径展示 */
  key: string
  /** 加载候选。空参数字 = 展示全量（由槽自己决定）。省略 = 纯填空槽（无候选）。 */
  load?(args: string): Promise<Candidate[]> | Candidate[]
  /** 选中一条。返回 true = 补全会话结束（关闭面板）。纯动作槽（无候选）可省略。 */
  onPick?(item: Candidate): Promise<boolean> | boolean
  /** 提示栏文案（该槽正在等用户输入时显示）。可按参数字动态给文案。 */
  prompt?: string | ((args: string) => string)
  /** 校验参数字。返回非空串 = 文本非法（提示栏变红）。 */
  validate?(args: string): string | null
  /** 参数字按 Enter 直接提交（手打路径）。返回 true = 消费掉。 */
  onCommit?(args: string): Promise<boolean> | boolean
  /** 就绪后提示栏文案（如「Enter 执行」）。 */
  commitHint?: string
}

/**
 * 一个输入命令：**字面量前缀** + 第一层槽。
 *
 * 前缀可以是多字符（`>>` / `>|`），匹配时最长优先 —— 所以 `>` 与 `>>` 是
 * 两个互不相干的命令，不需要在状态机里区分「变体」。
 */
export interface InputCommand {
  prefix: string
  /** 中文说明，供提示 / 帮助用 */
  zh?: string
  /** 进入该命令时的第一层槽 */
  layer(): CompletionLayer
}

/** `useCompletion` 的可选外部回调。 */
export interface CompletionHooks {
  /** 状态机改写了整行（如 Esc 退层），需要同步回输入框。 */
  onLine?(line: string): void
}

const DEBOUNCE_MS = 150
/** 面板固定显示的行数（tui 风格滑动窗口） */
const WINDOW = 10

/** 全角 → 半角（中文输入法下 `：` `＃` `》` `｜`）。只看前缀那几位。 */
const CHAR_NORM: Record<string, string> = {
  '：': ':',
  '＃': '#',
  '／': '/',
  '》': '>',
  '｜': '|',
}
/** 前缀最多看几位（够覆盖 `>>` / `>|` 这类双字符前缀）。 */
const MAX_PREFIX = 4

function normalizeLead(text: string): string {
  const n = Math.min(MAX_PREFIX, text.length)
  let out = ''
  for (let i = 0; i < n; i++) {
    const ch = text.charAt(i)
    out += CHAR_NORM[ch] ?? ch
  }
  return out + text.slice(n)
}

export function useCompletion(hooks?: CompletionHooks) {
  /** 已注册的命令（前缀可多字符，匹配时最长优先）。 */
  const commands: InputCommand[] = []

  /** 当前命令；null = 不在补全会话里 */
  const cmd = ref<InputCommand | null>(null)
  /** 层栈。当前槽是 `top`。 */
  const stack = ref<CompletionLayer[]>([])
  /** 整行原文（含前缀）—— 只用于回写输入框 / 展示。 */
  const line = ref('')
  /** 参数字 = 整行去掉命令前缀。**所有槽钩子的入参**。 */
  const args = ref('')
  /** 喂给 `load` 的筛选词（一般等于 args，多级槽可另给）。 */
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

  /** 是否处于「纯填空」槽：没有候选来源（只有提示栏 + onCommit）。 */
  const filling = computed(() => !top.value?.load)

  /**
   * 面板是否显示：有焦点 + 有会话 + 没被 Esc 收起。
   *
   * 不看有没有候选 —— 没匹配时也要弹出来，显示「没有匹配项」占位，
   * 让用户知道前缀生效了、只是没搜到。
   *
   * 纯填空槽例外：不弹列表，只显示提示栏。
   */
  const showing = computed(
    () =>
      focused.value &&
      !dismissed.value &&
      cmd.value !== null &&
      (!filling.value || items.value.length > 0),
  )

  /** 提示栏：栈顶槽有 prompt 时返回（函数形式按参数字求值），否则 null。 */
  const prompt = computed(() => {
    const p = top.value?.prompt
    if (!p) return null
    return typeof p === 'function' ? p(args.value) : p
  })

  /** 提示栏校验结果：非空串 = 当前输入非法。 */
  const invalid = computed(() => {
    const t = top.value
    if (!t?.validate) return null
    return t.validate(args.value)
  })

  /** 提示栏文本：有错误显示错误，否则提示语。 */
  const promptText = computed(() => {
    if (!prompt.value) return null
    return invalid.value || prompt.value
  })

  /** 该槽是否可提交（就绪态）。 */
  const canCommit = computed(() => !!top.value?.onCommit)

  /** 提示栏配色/状态：有错时给红色。 */
  const promptError = computed(() => !!invalid.value)

  let timer: ReturnType<typeof setTimeout> | undefined
  let inflight = false
  let pending: string | null = null
  /** 请求序号：清空 / 换命令后在飞的旧响应直接丢弃。 */
  let epoch = 0

  /** 注册一个命令（`/` `:` `#` `>` `>>` `>|` …）。 */
  function register(c: InputCommand): void {
    commands.push(c)
  }

  function focus(): void {
    focused.value = true
    dismissed.value = false
  }

  function blur(): void {
    focused.value = false
  }

  /** 彻底关闭会话：清空候选、栈、当前命令。 */
  function reset(): void {
    if (timer) clearTimeout(timer)
    pending = null
    inflight = false
    epoch++
    cmd.value = null
    stack.value = []
    line.value = ''
    args.value = ''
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

  /** 整行开头匹配命令：**最长前缀优先**。 */
  function match(text: string): { cmd: InputCommand; args: string } | null {
    const norm = normalizeLead(text)
    let best: InputCommand | null = null
    for (const c of commands) {
      if (!norm.startsWith(c.prefix)) continue
      if (!best || c.prefix.length > best.prefix.length) best = c
    }
    if (!best) return null
    return { cmd: best, args: norm.slice(best.prefix.length) }
  }

  /**
   * 输入框内容变化：匹配命令 → 定命令 + 参数字。
   *
   * 命令**换了**才重建栈（`>` → `>>` 是两个命令，重建是免费的、也是正确的）；
   * 命令没变就只是改参数字，已 push 的二级槽保持不动。
   */
  function type(text: string): void {
    if (dismissed.value) dismissed.value = false
    const m = match(text)
    if (!m) {
      if (cmd.value !== null) reset()
      return
    }
    if (cmd.value !== m.cmd) {
      reset() // epoch++：在飞的旧请求作废
      cmd.value = m.cmd
      stack.value = [m.cmd.layer()]
    } else if (!stack.value.length) {
      stack.value = [m.cmd.layer()]
    }
    line.value = text
    args.value = m.args
    query.value = m.args
    scheduleSearch(m.args)
  }

  /** 首个参数字立即搜，之后防抖。 */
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

  /** 压入一层新的候选（槽在 onPick 里调，实现二级补全）。 */
  function pushLayer(layer: CompletionLayer, q = ''): void {
    stack.value = [...stack.value, layer]
    args.value = q
    query.value = q
    items.value = []
    highlight.value = -1
    offset.value = 0
    // 纯填空槽：不弹候选，只显示提示栏（该槽没有 `load`）。
    if (layer.onCommit && !layer.load) return
    void search(q)
  }

  /** 弹出一层。栈只剩一层时返回 false（由调用方决定 dismiss）。 */
  function popLayer(): boolean {
    if (stack.value.length <= 1) return false
    stack.value = stack.value.slice(0, -1)
    // 回到上一层（如 `/` 菜单）：整行回退到只有命令前缀，候选重新按空查询拉
    line.value = cmd.value?.prefix ?? ''
    args.value = ''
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
    if (!item || !layer?.onPick) return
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
   * 纯填空槽虽然不弹候选列表，但键盘仍归这里：Esc 退一层、Enter 提交参数字。
   * 所以用 `cmd && !dismissed` 而不是 `showing` 作为门槛。
   */
  function handleKey(e: KeyboardEvent): boolean {
    if (!focused.value || dismissed.value || cmd.value === null) return false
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
      // 没有候选：参数字交给槽的 onCommit（手打提交）。
      const t = top.value
      if (t?.onCommit) {
        if (t.validate && t.validate(args.value)) {
          // 非法输入：不执行，但也不回落成发送 —— 提示栏会显示错误。
          e.preventDefault()
          return true
        }
        e.preventDefault()
        const arg = args.value
        void (async () => {
          const ok = await t.onCommit!(arg)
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
    /** 已注册的全部命令（`/help` 用它列菜单，不另维护一份清单）。 */
    commands: () => commands,
    // 状态（模板用）
    showing, focused, loading, path, top,
    visible, items, highlight, highlightRow, hasHighlight, offset,
    filling, prompt, promptText, promptError, invalid, canCommit,
    args, line,
    // 动作
    focus, blur, dismiss, reset, type, move, pick, pickIndex,
    pushLayer, popLayer, handleKey,
  }
}
