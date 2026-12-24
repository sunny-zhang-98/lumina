/**
 * 弹窗标准件：拿一个 `visible` ref，三件事一次办完
 *
 * 1. 开着占 `modal` 独占作用域 —— 背后那些 `y` / `t` 自动失效
 * 2. 注册「Esc 关闭」，`when` 直接吃 visible，状态一变清单就重算
 * 3. 关闭释放作用域；组件销毁由 register 自动注销
 *
 * 于是每个弹窗只要 `useModal(visible)` 一行。
 * `passive: true` 给纯展示浮层（键位表）用：照常拦按键，但不参与作用域过滤。
 */
import { watch, type Ref } from 'vue'
import { useCommands, cmd } from '@/composables/useCommands'

export function useModal(
  visible: Ref<boolean>,
  opts: { passive?: boolean; id?: string; desc?: string } = {},
): void {
  const { register, holdScope, holdPassiveScope } = useCommands()
  const hold = opts.passive ? holdPassiveScope : holdScope

  register({
    id: opts.id ?? 'modal.escape',
    keys: ['Escape'],
    scope: 'modal',
    desc: opts.desc ?? '关闭弹窗',
    allowInInput: true,
    when: () => visible.value,
    run: () => {
      visible.value = false
    },
  })

  let release: (() => void) | null = null
  watch(
    visible,
    open => {
      if (open && !release) release = hold('modal')
      else if (!open && release) {
        release()
        release = null
      }
    },
    { immediate: true },
  )
}
