// 补全的装配点：状态机 + 全部命令，一起建好返回。
//
// 命令的 `onPick` 只**进模式**（`useInputMode`），不自己执行 ——
// 「发」在 `ControlPanel` 里按 Enter，走 `useQuickForm.submit`。

import { useCompletion } from './useCompletion'
import { instructionCommand } from './instructionProvider'
import { toolCommand } from './toolProvider'
import { slashCommand, sceneCommands, popCommand, helpCommand } from './slashProvider'
import type { Instruction } from '@/api/instructions'
import type { ToolSuggestion } from '@/api/quickActions'
import type { SceneOp, SlashItem } from './slashProvider'

export interface CompletionStackDeps {
  currentStepId: () => string | null
  sopName: () => string | null
  /** 场景栈（底 → 顶）。`<<` 判断能不能弹、弹到哪。 */
  sceneStack: () => string[]
  onPickInstruction: (x: Instruction) => void
  onPickTool: (t: ToolSuggestion) => void
  onPickSlash: (s: SlashItem) => void
  /** 场景栈：`>` replace / `>>` push / `>|` reset */
  onPickScene: (op: SceneOp, sceneName: string, label: string) => void
  /** `<<`：直接弹出栈顶 */
  onPopScene: () => void
  /** `/send_command` 选中一条已存指令 */
  onPickSend?: (content: string) => void
  /** 选中后把整行写回输入框 */
  setInput?: (text: string) => void
  /** 状态机改写整行（Esc 弹层等），同步回输入框 */
  onLine?: (line: string) => void
}

export function useCompletionStack(deps: CompletionStackDeps) {
  const completion = useCompletion({ onLine: deps.onLine })

  const sceneDeps = {
    sopName: deps.sopName,
    sceneStack: deps.sceneStack,
    onPickNode: deps.onPickSlash,
    onPickScene: deps.onPickScene,
    onPopScene: deps.onPopScene,
    onPickSend: deps.onPickSend,
    pushLayer: completion.pushLayer,
    /** 已注册的全部命令 —— `/help` 靠它列菜单，不另维护一份清单。 */
    allCommands: () => completion.commands(),
    /** `/help` 选中后回填前缀到输入框。 */
    setInput: (text: string) => deps.setInput?.(text),
  }

  completion.register(instructionCommand({ onPickInstruction: deps.onPickInstruction }))
  completion.register(
    toolCommand({
      currentStepId: deps.currentStepId,
      onPickTool: deps.onPickTool,
    }),
  )
  completion.register(slashCommand(sceneDeps))
  for (const c of sceneCommands(sceneDeps)) completion.register(c)
  completion.register(popCommand(sceneDeps))
  completion.register(helpCommand(sceneDeps))

  return { completion }
}
