// 命令：`#`（历史消息）。候选来自「我发过的话」，选中 = **填进输入框**，
// 不进任何模式 —— Enter 发送还是 Ctrl+Enter 接指令节点，由用户自己决定。

import { suggestUserTexts, type HistoryText } from '../api/history'
import type { Candidate, CompletionLayer, InputCommand } from './useCompletion'

const MAX_CANDIDATES = 50

interface Deps {
  /** 选中一条历史正文：填进输入框。 */
  onPickHistory: (text: string) => void
}

function toCandidate(x: HistoryText, i: number): Candidate {
  return {
    id: `${x.text}:${i}`,
    label: x.text,
    raw: x,
  }
}

export function historyCommand(deps: Deps): InputCommand {
  return {
    prefix: '#',
    zh: '历史消息',
    layer(): CompletionLayer {
      return {
        key: '历史消息',
        load: async (args: string) => {
          const list = await suggestUserTexts(args, MAX_CANDIDATES)
          return list.map(toCandidate)
        },
        onPick(item) {
          deps.onPickHistory((item.raw as HistoryText).text)
          // 返回 true = 补全会话结束
          return true
        },
      }
    },
  }
}
