/**
 * 补全选中的「结果类型」—— 跨 `useCompletionStack` / `InputBox` / `ControlPanel`
 * 传递的共享类型。
 */

import type { ToolSuggestion } from '@/api/quickActions'
import type { SlashItem } from './slashProvider'

/**
 * 补全选中（`:` / `/`）的载荷。
 */
export type QuickPick =
  | { kind: 'tool'; data: ToolSuggestion }
  | { kind: 'slash'; data: SlashItem }

export type { ToolSuggestion, SlashItem }
