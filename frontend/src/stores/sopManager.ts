/**
 * SOP 管理弹窗的开关 —— 全局可开（导航栏 / ChatView / 策略面板都要开它），
 * 但弹窗组件本身只挂一份（`App.vue`）。
 *
 * 只是个「要打开」的意图 + 选中项，弹窗自己负责数据加载。
 */
import { ref } from 'vue'
import { defineStore } from 'pinia'

export type SopManagerTab = 'sop' | 'scenes' | 'tools' | 'policies'

export interface SopManagerOpenOpts {
  /** 选中的 SOP 名；空 = 用第一个。 */
  sop?: string | null
  /** 场景 tab 下要选中的场景名。 */
  scene?: string | null
  /** 打开时选中的 tab。 */
  tab?: SopManagerTab
  /** 策略 tab 下要定位的策略名。 */
  policy?: string | null
}

export const useSopManager = defineStore('sopManager', () => {
  const visible = ref(false)
  const sop = ref('')
  const scene = ref('')
  const tab = ref<SopManagerTab>('sop')
  const policy = ref('')

  function open(opts: SopManagerOpenOpts = {}): void {
    sop.value = opts.sop ?? ''
    scene.value = opts.scene ?? ''
    tab.value = opts.tab ?? 'sop'
    policy.value = opts.policy ?? ''
    visible.value = true
  }

  return { visible, sop, scene, tab, policy, open }
})
