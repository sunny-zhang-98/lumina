// 命令：`#`（指令）。选中只**进入指令模式**，不填输入框、不计次 ——
// 真正的「发」在指令模式里按 Enter（见 `useInputMode` / `ControlPanel`）。

import { suggestInstructions, type Instruction } from '../api/instructions'
import type { Candidate, CompletionLayer, InputCommand } from './useCompletion'

const MAX_CANDIDATES = 50

interface Deps {
  /** 选中一条指令：由 `ControlPanel` 切到指令模式。 */
  onPickInstruction: (x: Instruction) => void
}

function toCandidate(x: Instruction, i: number): Candidate {
  return {
    id: `${x.id ?? ''}:${x.content}:${i}`,
    label: x.content,
    note: x.note || undefined,
    tag: x.from_history ? '常用' : undefined,
    count: x.use_count,
    raw: x,
  }
}

export function instructionCommand(deps: Deps): InputCommand {
  return {
    prefix: '#',
    zh: '指令',
    layer(): CompletionLayer {
      return {
        key: '指令',
        load: async (args: string) => {
          const list = await suggestInstructions(args, MAX_CANDIDATES)
          return list.map(toCandidate)
        },
        onPick(item) {
          deps.onPickInstruction(item.raw as Instruction)
          // 返回 true = 补全会话结束（面板关闭，让位给指令模式）
          return true
        },
      }
    },
  }
}
