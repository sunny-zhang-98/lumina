/**
 * 输入区的「模式」状态机：input / instruction / tool。
 *
 * 以前只有「引导符触发的候选列表」，选中即生效 —— 指令选中就把内容填进输入框
 * 并计次（选和发重合），`/` 的 route / switch_mode 更是选中就执行。
 *
 * 现在统一成两阶段：
 *   - 选：候选列表里挑一条 → **进入对应模式**，什么都不执行
 *   - 发：在模式里按 Enter 才算数
 *
 * 三种模式：
 *   - `input`        输入框可输，Enter 发送消息
 *   - `instruction`  只读展示选中的指令，Enter 发送，Esc 返回
 *   - `tool`         工具 / 固定项：表单或确认区，Enter 执行，Esc 返回
 *
 * Esc 在 instruction / tool 里一律「回到 input 并清空选中」，不在模式间互跳。
 */

import { ref } from 'vue'
import type { Instruction } from '@/api/instructions'
import type { ToolSuggestion } from '@/api/quickActions'
import type { SlashItem } from './slashProvider'

export type InputMode = 'input' | 'instruction' | 'tool'

export type Selection =
  | { kind: 'instruction'; data: Instruction }
  | { kind: 'tool'; data: ToolSuggestion }
  | {
      kind: 'slash'
      data: SlashItem
      modeId?: string
      modeLabel?: string
      /** `route`：要跳去的 `user_talk` 节点 */
      targetStepId?: string
      targetLabel?: string
    }

export function useInputMode() {
  const mode = ref<InputMode>('input')
  const selected = ref<Selection | null>(null)

  /** 选中一条指令 → 进入指令模式（只读）。 */
  function pickInstruction(x: Instruction): void {
    selected.value = { kind: 'instruction', data: x }
    mode.value = 'instruction'
  }

  /** 选中一个工具 → 进入工具模式（表单）。 */
  function pickTool(t: ToolSuggestion): void {
    selected.value = { kind: 'tool', data: t }
    mode.value = 'tool'
  }

  /** 选中一个 `/` 固定项 → 进入工具模式（确认区 / 表单）。 */
  function pickSlash(item: SlashItem): void {
    selected.value = { kind: 'slash', data: item }
    mode.value = 'tool'
  }

  /** `switch_mode` 二级补全选中一个模式：仍停在工具模式，只是补上 modeId。 */
  function pickMode(modeId: string, modeLabel: string): void {
    if (selected.value?.kind !== 'slash') return
    selected.value = { ...selected.value, modeId, modeLabel }
  }

  /** `route` 二级补全选中一个 `user_talk` 节点：同上，补上 targetStepId。 */
  function pickRoute(stepId: string, label: string): void {
    if (selected.value?.kind !== 'slash') return
    selected.value = { ...selected.value, targetStepId: stepId, targetLabel: label }
  }

  /** Esc：回到输入模式，清空选中。 */
  function backToInput(): void {
    mode.value = 'input'
    selected.value = null
  }

  /** 当前选中的指令（模式不对时是 null）。 */
  function instruction(): Instruction | null {
    return selected.value?.kind === 'instruction' ? selected.value.data : null
  }

  /** 当前选中的工具（模式不对时是 null）。 */
  function tool(): ToolSuggestion | null {
    return selected.value?.kind === 'tool' ? selected.value.data : null
  }

  /** 当前选中的 `/` 固定项（模式不对时是 null）。 */
  function slash(): {
    item: SlashItem
    modeId?: string
    modeLabel?: string
    targetStepId?: string
    targetLabel?: string
  } | null {
    if (selected.value?.kind !== 'slash') return null
    const { data, modeId, modeLabel, targetStepId, targetLabel } = selected.value
    return { item: data, modeId, modeLabel, targetStepId, targetLabel }
  }

  return {
    mode,
    selected,
    pickInstruction,
    pickTool,
    pickSlash,
    pickMode,
    pickRoute,
    backToInput,
    instruction,
    tool,
    slash,
  }
}
