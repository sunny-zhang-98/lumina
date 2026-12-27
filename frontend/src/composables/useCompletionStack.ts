// 补全的装配点：状态机 + 三个 Provider，一起建好返回。
//
// 现在 Provider 的 `onPick` 只**进模式**（`useInputMode`），不再自己执行 ——
// 「发」在 `ControlPanel` 里按 Enter，走 `useQuickForm.submit`。

import { useCompletion } from './useCompletion'
import { instructionProvider } from './instructionProvider'
import { toolProvider } from './toolProvider'
import { slashProvider, sceneProvider } from './slashProvider'
import type { Instruction } from '@/api/instructions'
import type { ToolSuggestion } from '@/api/quickActions'
import type { SlashItem } from './slashProvider'

export interface CompletionStackDeps {
  currentStepId: () => string | null
  sopName: () => string | null
  onPickInstruction: (x: Instruction) => void
  onPickTool: (t: ToolSuggestion) => void
  onPickSlash: (s: SlashItem) => void
  /** `>` 选中一个 scene */
  onPickScene: (sceneName: string, label: string) => void
  /** `/send_command` 选中一条已存指令 */
  onPickSend?: (content: string) => void
  /** 选中后把整行写回输入框 */
  setInput?: (text: string) => void
  /** 状态机改写整行（Esc 弹层等），同步回输入框 */
  onLine?: (line: string) => void
}

export function useCompletionStack(deps: CompletionStackDeps) {
  const completion = useCompletion({ onLine: deps.onLine })

  completion.register(instructionProvider({ onPickInstruction: deps.onPickInstruction }))
  completion.register(toolProvider({
    currentStepId: deps.currentStepId,
    onPickTool: deps.onPickTool,
  }))
  completion.register(slashProvider({
    sopName: deps.sopName,
    onPickNode: deps.onPickSlash,
    onPickScene: deps.onPickScene,
    onPickSend: deps.onPickSend,
    pushLayer: completion.pushLayer,
  }))
  completion.register(sceneProvider({
    sopName: deps.sopName,
    onPickNode: deps.onPickSlash,
    onPickScene: deps.onPickScene,
    pushLayer: completion.pushLayer,
  }))

  return { completion }
}
