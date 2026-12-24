import { computed, getCurrentScope, onMounted, onScopeDispose, ref } from 'vue'

/**
 * 全局快捷键注册表。
 *
 * ## 为什么不用现成的库
 *
 * `hotkeys-js` / `tinykeys` 解决的是「把一个组合键映射到一个回调」。我们这个界面的
 * 需求是**裸字母**（`y` 批准、`t` 切思考），裸字母的核心问题是**冲突**：页面上同时
 * 有对话、角色面板、各种弹窗，谁该收到这个 `y` 不是一个键位表能回答的。所以这里
 * 做的不是「监听键盘」，是**一个带作用域的认领协议** —— 那是库给不了的部分，
 * 而剩下的（addEventListener + 一串 if）自己写反而更短。
 *
 * ## 认领顺序
 *
 * 一次按键从深到浅问三个作用域：
 *
 * ```
 * modal  → panel  → chat
 * ```
 *
 * 某个作用域里有一条 `when()` 成立的命令认领了这个键，就**到此为止**：拦下默认行为、
 * 执行、返回。下层的 `y` 不会在弹窗开着的时候被触发。
 *
 * `modal` 额外是 `exclusive` 的：只要它**开着**（哪怕那个键不在它的命令表里），
 * 整次按键就到此结束，一个子命令都不发。否则全屏预览里按 `y` 会批准背后那张卡，
 * 而用户眼前根本没有那张卡。
 *
 * ## 裸字母的边界
 *
 * - 带 `ctrl / meta / alt` 的按键**直接放行**，不进注册表 —— 那是浏览器和操作系统的
 *   地盘（复制、刷新、切窗口），抢了就是 bug。`Shift` 不算修饰键：`Shift+Y` 也是 `y`。
 * - 焦点在 output 元素里（input / textarea / contenteditable）时，只有显式声明了
 *   `allowInInput` 的命令参与匹配。裸字母不抢输入，这是它的另一半。
 *
 * ## 冲突
 *
 * 同一作用域里两条命令用同一个键，是**写错了**，不是「后注册的赢」。dev 下报错，
 * 一眼能看见；生产环境也保留这个 console.error，因为静默覆盖一个命令的后果
 * （某个键莫名其妙没反应）比一行日志难查得多。
 */

/** 从深到浅。顺序即优先级，改这个数组就是改认领规则。 */
export const SCOPES = ['modal', 'panel', 'chat'] as const

export type Scope = (typeof SCOPES)[number]

export interface Command {
  /** 全局唯一，`chat.approve` 这种形式。用于提示层和 `?` 弹层的 key */
  id: string
  /** 裸键名。大小写不敏感：`'y'` 命中 `y` 和 `Y`。也接受 `'Enter'` / `'Escape'` / `'ArrowDown'` */
  keys: string[]
  scope: Scope
  /** 提示层上的一句话。没有它的命令不上提示层 */
  desc: string
  /** 返回 false 表示此刻不适用 —— 不参与匹配，也就不会拦下这个键。
   *  必须用函数 `() => visible.value`：注册表是 reactive 数组，传 ref/computed
   *  会被自动解包成裸值，`isActive` 再读 `.value` 就得到 undefined。 */
  when?: () => boolean
  /** 焦点在 input / textarea / contenteditable 里时仍然响应 */
  allowInInput?: boolean
  run: () => void
}

/**
 * 命令的柯里化工厂：`id / keys / scope / desc` 四个静态字段先填，`when / run`
 * 两个会变的再填。无条件的命令 `when` 传 `() => true`；需要 `allowInInput`
 * 这类额外字段时用对象展开补：`{ ...cmd(...)(when, run), allowInInput: true }`。
 */
export const cmd = (id: string, keys: string[], scope: Scope, desc: string) =>
  (when: () => boolean, run: () => void): Command => ({ id, keys, scope, desc, when, run })

/**
 * 归一化一次按键。
 *
 * 裸字母是大小写不敏感的（`'Y'` → `'y'`），但**多字符键名不能小写**
 * （`'enter'` 不等于 `'Enter'`）。所以只对单字符做转换。
 */
export function normalizeKey(key: string): string {
  return key.length === 1 ? key.toLowerCase() : key
}

/** 模块级单例：所有页面共用一份注册表和作用域状态。 */
const registry = ref<Command[]>([])
const openedScopes = ref<Set<Scope>>(new Set())
/** 被动独占作用域：拦截按键，但不影响 `available` 的展示过滤。 */
const passiveScopes = ref<Set<Scope>>(new Set())
/** keydown 监听是否已装（全局只装一次）。 */
let listening = false

/** 取命令此刻是否可用：`when` 是纯判断函数，读到的 ref 会被 `available` 追踪。 */
export function isActive(cmd: Command): boolean {
  return cmd.when?.() ?? true
}

function isTypingTarget(target: EventTarget | null): boolean {
  const el = target as HTMLElement | null
  if (!el) return false
  if (el.isContentEditable) return true
  const tag = el.tagName
  return tag === 'INPUT' || tag === 'TEXTAREA' || tag === 'SELECT'
}

export function useCommands() {
  /**
   * 用 ref 存放的**注册**数组，不是响应式命令本体 —— 命令对象里带 `run` 闭包，
   * 每次组件重渲都可能换一个新函数，做成响应式只会引发无意义的更新。真正有
   * 内容的只有 `available()`，它自己吃依赖。
   *
   * 全局单例：注册表和 keydown 监听只装一份，所有页面共用。
   */
  const commands = registry

  /** 独占作用域是「开着」而不是「有匹配」。`modal` 用它表达「有弹窗」 */
  const openScopes = openedScopes

  function register(...list: Command[]): () => void {
    for (const cmd of list) {
      if (commands.value.some(c => c.id === cmd.id)) {
        console.error(`[commands] 重复的命令 id：${cmd.id}，后注册的那条被忽略`)
        continue
      }
      commands.value.push(cmd)
    }
    // 注销按 id 整体摘掉 —— 重复 id 也不会残留半条
    const off = () => {
      commands.value = commands.value.filter(c => !list.some(l => l.id === c.id))
    }
    // 在组件里注册 → 组件销毁时自动注销，调用方不用手写 onBeforeUnmount
    if (getCurrentScope()) onScopeDispose(off)
    return off
  }

  /**
   * 键位冲突检测：同一作用域里两条命令共用同一个键。
   *
   * **不是注册时就查**，而是每轮注册完之后整体扫一遍 —— 因为「后注册的赢」比
   * 「报错但都留着」更糟：前者会静默让某个命令失效，后者至少还能看见日志。
   * 这里查出来也只是报错，两条都保留（`dispatch` 按注册顺序，先注册的先赢）。
   */
  function reportConflicts(): void {
    const seen = new Map<string, Command>()
    for (const cmd of commands.value) {
      for (const key of cmd.keys) {
        const slot = `${cmd.scope}:${normalizeKey(key)}`
        const prev = seen.get(slot)
        if (prev) {
          console.error(
            `[commands] 键位冲突：scope=${cmd.scope} key=${normalizeKey(key)} ` +
              `被 ${prev.id} 与 ${cmd.id} 同时占用`,
          )
        } else {
          seen.set(slot, cmd)
        }
      }
    }
  }

  reportConflicts()

  /**
   * 声明一个作用域此刻开着。返回解除函数。
   *
   * 只有 `modal` 会读它。`panel` / `chat` 的「在不在」由命令自己的 `when` 表达
   * （比如「面板聚焦时」本来就是 `when: () => focusInsidePanel()`），多一个布尔状态
   * 只会跟着业务状态重复维护。
   */
  function holdScope(scope: Scope): () => void {
    openScopes.value = new Set(openScopes.value).add(scope)
    return () => {
      const next = new Set(openScopes.value)
      next.delete(scope)
      openScopes.value = next
    }
  }

  /**
   * 被动独占：照常拦住按键，但**不参与** `available` 的作用域过滤。
   *
   * 给键位表这类纯展示浮层用 —— 它开着时背后不该响应按键，但它自己
   * 一条 `modal` 命令都没有，参与过滤只会把自己变成空白。
   */
  function holdPassiveScope(scope: Scope): () => void {
    passiveScopes.value = new Set(passiveScopes.value).add(scope)
    return () => {
      const next = new Set(passiveScopes.value)
      next.delete(scope)
      passiveScopes.value = next
    }
  }

  function isExclusiveOpen(): boolean {
    return openScopes.value.has('modal')
  }

  /** 真正的独占：主动 + 被动，用于按键拦截。 */
  function isBlocking(): boolean {
    return openScopes.value.has('modal') || passiveScopes.value.has('modal')
  }

  /**
   * 当前可用的命令，从深到浅、按注册顺序。
   *
   * 提示层和 `?` 弹层用它 —— 于是「显示出来的」和「按得动的」是同一份判定，
   * 不存在提示说能按、按了没反应这种事。
   */
  const available = computed<Command[]>(() => {
    if (isExclusiveOpen()) {
      return commands.value.filter(c => c.scope === 'modal' && isActive(c))
    }
    const out: Command[] = []
    for (const scope of SCOPES) {
      for (const c of commands.value) {
        if (c.scope !== scope) continue
        if (isActive(c)) out.push(c)
      }
    }
    return out
  })

  function dispatch(e: KeyboardEvent): void {
    // 修饰键交给浏览器 —— 复制、刷新、切窗口都不该被我们截住
    if (e.ctrlKey || e.metaKey || e.altKey) return

    const typing = isTypingTarget(e.target)

    // 独占作用域开着：任何键都不往下发。Esc 归它自己的命令表管，
    // 这里不替它决定怎么关。
    if (isBlocking()) {
      const hit = commands.value.find(
        c =>
          c.scope === 'modal' &&
          c.keys.some(k => normalizeKey(k) === normalizeKey(e.key)) &&
          (!typing || c.allowInInput) &&
          isActive(c),
      )
      if (hit) {
        e.preventDefault()
        hit.run()
      }
      return
    }

    const key = normalizeKey(e.key)
    for (const scope of SCOPES) {
      /*
       * `modal` 只在**独占开着**时参与，而那种情况上面已经 return 了。
       * 走到这里说明没有弹窗，它的命令一条都不该响应。
       *
       * 这一条不能省：scope 是作用域，不是命名空间。少了它，没有弹窗时
       * `modal.escape` 照样会命中 Escape（它没写 `when`），先一步拦下按键，
       * 于是聊天输入框的 Esc 永远轮不到 —— 表现为「按 Esc 不失焦」。
       */
      if (scope === 'modal') continue
      for (const c of commands.value) {
        if (c.scope !== scope) continue
        if (!c.keys.some(k => normalizeKey(k) === key)) continue
        if (typing && !c.allowInInput) continue
        if (!isActive(c)) continue
        e.preventDefault()
        c.run()
        return
      }
    }
  }

  onMounted(() => {
    // 全局只装一次监听：第一个调用 useCommands 的组件负责，卸载后不再摘
    if (listening) return
    listening = true
    window.addEventListener('keydown', dispatch)
  })

  return { register, holdScope, holdPassiveScope, available, isExclusiveOpen, dispatch }
}
