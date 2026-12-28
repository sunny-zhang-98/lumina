/**
 * 输入区的「模式」状态机：input / instruction / tool。
 *
 * 两阶段：选中只进模式，Enter 才执行。
 * `/` 固定项只剩 `send_command`；`>` 跳场景。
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
      /** `>` 选中要跳去的 scene */
      sceneName?: string
      sceneLabel?: string
      /** `>>` / `>|` / `>` 栈操作种类 */
      sceneOp?: 'push' | 'replace' | 'reset'
    }

export function useInputMode() {
  const mode = ref<InputMode>('input')
  const selected = ref<Selection | null>(null)

  function pickInstruction(x: Instruction): void {
    selected.value = { kind: 'instruction', data: x }
    mode.value = 'instruction'
  }

  function pickTool(t: ToolSuggestion): void {
    selected.value = { kind: 'tool', data: t }
    mode.value = 'tool'
  }

  function pickSlash(item: SlashItem): void {
    selected.value = { kind: 'slash', data: item }
    mode.value = 'tool'
  }

  /** 场景栈命令选中一个 scene：仍停在工具模式，补上 sceneName + 操作种类。 */
  function pickScene(
    sceneName: string,
    sceneLabel: string,
    sceneOp: 'push' | 'replace' | 'reset',
  ): void {
    if (selected.value?.kind !== 'slash') return
    selected.value = { ...selected.value, sceneName, sceneLabel, sceneOp }
  }

  function backToInput(): void {
    mode.value = 'input'
    selected.value = null
  }

  function instruction(): Instruction | null {
    return selected.value?.kind === 'instruction' ? selected.value.data : null
  }

  function tool(): ToolSuggestion | null {
    return selected.value?.kind === 'tool' ? selected.value.data : null
  }

  function slash(): {
    item: SlashItem
    sceneName?: string
    sceneLabel?: string
    sceneOp?: 'push' | 'replace' | 'reset'
  } | null {
    if (selected.value?.kind !== 'slash') return null
    const { data, sceneName, sceneLabel, sceneOp } = selected.value
    return { item: data, sceneName, sceneLabel, sceneOp }
  }

  return {
    mode,
    selected,
    pickInstruction,
    pickTool,
    pickSlash,
    pickScene,
    backToInput,
    instruction,
    tool,
    slash,
  }
}
