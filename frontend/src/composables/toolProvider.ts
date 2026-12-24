// Provider：`:`（工具）—— 候选工具经 `suggest` 拉取，选中后交给表单。
//
// 选中工具时把表单数据交给 `onPickTool`（由 ChatView 传给表单 composable），
// 并返回 true 结束补全会话 —— 表单是栈外的终点，不由这套状态机管。

import { suggestTools, type ToolSuggestion } from '../api/quickActions'
import type { Candidate, CompletionLayer, CompletionProvider } from './useCompletion'

interface Deps {
  currentStepId: () => string | null
  /** 选中一个工具：开表单 */
  onPickTool: (t: ToolSuggestion) => void
}

function toCandidate(t: ToolSuggestion, i: number): Candidate {
  return {
    id: `${t.tool}:${i}`,
    // 主显示英文（`api_name` 下划线写法，敲得进去）；中文名只做副标题。
    label: t.api_name || t.tool,
    sub: t.chinese_name || undefined,
    tag: t.from_history ? '常用' : '已存',
    count: t.use_count > 0 ? t.use_count : undefined,
    raw: t,
  }
}

export function toolProvider(deps: Deps): CompletionProvider {
  return {
    trigger: ':',
    layer(): CompletionLayer {
      return {
        key: '工具',
        load: async (q: string) => {
          const list = await suggestTools(deps.currentStepId(), q, 10)
          return list.map(toCandidate)
        },
        onPick(item) {
          deps.onPickTool(item.raw as ToolSuggestion)
          return true
        },
      }
    },
  }
}
