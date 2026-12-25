// 补全的装配点：状态机 + 三个 Provider，一起建好返回。
//
// 现在 Provider 的 `onPick` 只**进模式**（`useInputMode`），不再自己执行 ——
// 「发」在 `ControlPanel` 里按 Enter，走 `useQuickForm.submit`。

import { useCompletion } from './useCompletion'
import { instructionProvider } from './instructionProvider'
import { toolProvider } from './toolProvider'
import { slashProvider, routeProvider } from './slashProvider'
import type { Instruction } from '@/api/instructions'
import type { ToolSuggestion } from '@/api/quickActions'
import type { SlashItem } from './slashProvider'

export interface CompletionStackDeps {
  currentStepId: () => string | null
  sopName: () => string | null
  /** 选中一条指令 → 进指令模式 */
  onPickInstruction: (x: Instruction) => void
  /** 选中一个工具 → 进工具模式 */
  onPickTool: (t: ToolSuggestion) => void
  /** 选中一个 `/` 固定项 → 进工具模式 */
  onPickSlash: (s: SlashItem) => void
  /** `switch_mode` 二级补全选中一个 mode */
  onPickMode: (modeId: string, label: string) => void
  /** `route` 二级补全选中一个 `scene` 节点 */
  onPickRoute: (stepId: string, label: string) => void
}

export function useCompletionStack(deps: CompletionStackDeps) {
  const completion = useCompletion()

  completion.register(instructionProvider({ onPickInstruction: deps.onPickInstruction }))
  completion.register(toolProvider({
    currentStepId: deps.currentStepId,
    onPickTool: deps.onPickTool,
  }))
  completion.register(slashProvider({
    sopName: deps.sopName,
    onPickNode: deps.onPickSlash,
    onPickMode: deps.onPickMode,
    onPickRoute: deps.onPickRoute,
    pushLayer: completion.pushLayer,
  }))
  completion.register(routeProvider({
    sopName: deps.sopName,
    onPickNode: deps.onPickSlash,
    onPickMode: deps.onPickMode,
    onPickRoute: deps.onPickRoute,
    pushLayer: completion.pushLayer,
  }))

  return { completion }
}
