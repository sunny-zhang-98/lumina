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
  /** `route` 二级补全选中一个 `scene` 节点 */
  onPickRoute: (stepId: string, label: string) => void
  /** `/send` 选中一条已存指令 */
  onPickSend?: (content: string) => void
  /** 填空题（`/scene` `/prune`）提交参数 */
  onCommitText?: (kind: 'scene' | 'prune', text: string) => void
  /** 填空题选中命令后，把整行写回输入框 */
  setInput?: (text: string) => void
  /** `switch_mode` 选中 / 手打一个模式 */
  onCommitMode?: (modeId: string, label: string) => void
  /** `switch_mode` 手打模式名 → 找 id */
  onCommitModeByName?: (name: string) => string | null | Promise<string | null>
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
    onPickRoute: deps.onPickRoute,
    onPickSend: deps.onPickSend,
    onCommitText: deps.onCommitText,
    setInput: deps.setInput,
    onCommitMode: deps.onCommitMode,
    onCommitModeByName: deps.onCommitModeByName,
    pushLayer: completion.pushLayer,
  }))
  completion.register(routeProvider({
    sopName: deps.sopName,
    onPickNode: deps.onPickSlash,
    onPickRoute: deps.onPickRoute,
    pushLayer: completion.pushLayer,
  }))

  return { completion }
}
