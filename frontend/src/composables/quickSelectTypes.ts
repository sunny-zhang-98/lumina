/**
 * 补全选中的「结果类型」—— 跨 `useCompletionStack` / `InputBox` / `ControlPanel`
 * 传递的共享类型。
 *
 * 这些类型本来分散在各 Provider（`instructionProvider` / `toolProvider` /
 * `slashProvider`）以及 `api/*` 里。`InputBox` 只负责把它们原样 emit 出去，
 * `ControlPanel` 再接住推进模式状态机，两边都需要同一个形状；放在一处后
 * emit 定义与处理函数就能写具体类型，不再用 `any`。
 */

import type { Instruction } from '@/api/instructions'
import type { ToolSuggestion } from '@/api/quickActions'
import type { SlashItem } from './slashProvider'

/**
 * 补全选中（`#` / `:` / `/`）的载荷。
 *
 * 用 discriminated union，`kind` 决定 `data` 的具体类型：
 *   - `instruction`：`data` 是 `Instruction`
 *   - `tool`：`data` 是 `ToolSuggestion`
 *   - `slash`：`data` 是 `SlashItem`
 */
export type QuickPick =
  | { kind: 'instruction'; data: Instruction }
  | { kind: 'tool'; data: ToolSuggestion }
  | { kind: 'slash'; data: SlashItem }

/** `switch_mode` 二级补全选中一个工作模式时的载荷。 */
export interface PickModePayload {
  modeId: string
  modeLabel: string
}

/** `route` 二级补全选中一个 `user_talk` 节点时的载荷。 */
export interface PickRoutePayload {
  stepId: string
  targetLabel: string
}

export type { Instruction, ToolSuggestion, SlashItem }
