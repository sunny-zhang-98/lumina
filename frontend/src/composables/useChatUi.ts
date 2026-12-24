import { inject, provide, type ComputedRef, type InjectionKey } from 'vue'
import type { Provider, TrustSpec } from '@/api/chat'

/** 工作模式下拉项的精简形状。 */
export interface WorkModeItem {
  id: string
  name: string
  tool_auto_run?: Record<string, boolean>
}

/**
 * 控件栏（输入模式底部那一排）需要读的状态 + 需要调的动作。
 *
 * `ChatView` 是唯一的提供方（`provideControlBar`），`ControlBar` 是唯一的
 * 消费方（`useControlBar`）。中间层 `ControlPanel` 完全不碰 —— 这些是会话级
 * UI 配置，不是输入区自己的状态，没理由当 props 传一路。
 *
 * `ChatView` 用 `computed` 组装成一个对象提供下去，所以下面每个字段都是
 * 响应式的，读的时候会自动追踪。
 */
export interface ControlBarContext {
  // ── 状态 ──
  showThinking: boolean
  soundEnabled: boolean
  workModes: WorkModeItem[]
  currentMode: WorkModeItem | null
  modeId: string | null
  currentModeId: string | null
  sopMetaTools: boolean
  offlineModeTools: string[]
  trustLevels: TrustSpec[]
  trustLevel: number
  providers: Provider[]
  selectedModelId: string
  isStreaming: boolean
  sessionId: string | null

  // ── 动作 ──
  setShowThinking: (v: boolean) => void
  toggleSound: () => void
  editMode: (id: string) => void
  changeTrust: (level: number) => void
  selectModel: (id: string) => void
}

const KEY: InjectionKey<ComputedRef<ControlBarContext>> = Symbol('control-bar')

/** `ChatView` 里调用：传一个 `computed`，值变了下游自动跟上。 */
export function provideControlBar(ctx: ComputedRef<ControlBarContext>): void {
  provide(KEY, ctx)
}

/**
 * `ControlBar` 里调用。取不到说明没人 provide（开发期接线错误）。
 *
 * 注入的是 `ComputedRef`（`ChatView` 那边每次重建整份对象），直接返回它的话
 * 调用方得写 `bar.value.x`。这里用 Proxy 把属性读取转发到 `.value` 上：
 * 渲染时读 `bar.x` 就等于读 `computed.value.x`，依赖追踪照常成立。
 */
export function useControlBar(): ControlBarContext {
  const ctx = inject(KEY)
  if (!ctx) throw new Error('ControlBar 缺少 control-bar 上下文：须由 ChatView 提供')
  return new Proxy({} as ControlBarContext, {
    get: (_target, key: string) => (ctx.value as unknown as Record<string, unknown>)[key],
  })
}

/** 信任度档位的显示名（找不到就回退成「N 档」）。 */
export function trustLabelOf(levels: TrustSpec[], level: number): string {
  return levels.find(t => t.level === level)?.label ?? `${level} 档`
}
