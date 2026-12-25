// tool 模式的执行器：参数草稿 + 提交（执行 / 存节点）。
//
// 「选中了什么」不在这里 —— 那是 `useInputMode` 的 `selected`。这里只负责：
//   - 草稿 `values`（跟着选中项初始化）
//   - `submit(withNode)`：`withNode = false` 只执行；`true` 先 `apply-after` 再执行
//   - `/` 固定项的分支：route / switch_mode / prune / scene
//
// 按 Enter 还是 Ctrl+Enter 只对**工具**有区别（只执行 vs 存节点再执行）；
// `/` 固定项一律存节点再走上去，`route` 是跳到已有节点、不存。
//
// 顺序是「先存节点再执行」：存失败就整个不动，用户能看到原因。

import { ref } from 'vue'
import { applyAfter, runTool, type NewNode, type ToolSuggestion } from '../api/quickActions'
import { nextStep, routeTo } from '../api/flow'
import type { SlashItem } from './slashProvider'

interface Options {
  sessionId: () => string | null
  currentStepId: () => string | null
  sopName: () => string | null
  onNodeInserted?: () => void
  /** 执行成功 / 关闭后，由 `ControlPanel` 退回输入模式。 */
  onDone?: () => void
  /** `/send_command` 确认：把这段文字当作消息发出去。 */
  onSendText?: (content: string) => void
}

export interface QuickSelection {
  tool?: ToolSuggestion | null
  slash?: {
    item: SlashItem
    modeId?: string
    modeLabel?: string
    targetStepId?: string
    targetLabel?: string
  } | null
}

export function useQuickForm(opts: Options) {
  /** 字段草稿。`__title` 是内部字段，不属于工具参数。 */
  const values = ref<Record<string, unknown>>({})
  const busy = ref(false)
  /** 进入 tool 模式时按选中项重置草稿。 */
  function init(sel: QuickSelection): void {
    values.value = sel.tool ? { ...(sel.tool.params ?? {}) } : {}
  }

  function setField(key: string, value: unknown): void {
    values.value = { ...values.value, [key]: value }
  }

  /** 存节点，返回新节点 id（`withNode = false` 时返回 null）。 */
  async function saveNode(withNode: boolean, n: NewNode): Promise<string | null> {
    if (!withNode) return null
    const sop = opts.sopName()
    const after = opts.currentStepId()
    if (!sop || !after) throw new Error('当前会话没有绑 SOP 或节点')
    const { node_id } = await applyAfter(sop, after, n)
    opts.onNodeInserted?.()
    return node_id
  }

  /** 走到刚存下的节点：由流程执行器执行它，并接着往下推进。 */
  async function advance(sid: string, nodeId: string | null): Promise<void> {
    if (nodeId) await nextStep(sid, nodeId)
  }

  /** 提交。`withNode = true` 时执行并存节点。返回是否成功。 */
  async function submit(sel: QuickSelection, withNode: boolean): Promise<boolean> {
    if (busy.value) return false
    const sid = opts.sessionId()
    if (!sid) return false

    const t = sel.tool ?? null
    const s = sel.slash ?? null
    if (!t && !s) return false

    const params = { ...values.value }
    const titleText = params.__title
    delete params.__title

    busy.value = true
    try {
      if (s) {
        const item = s.item
        if (item.kind === 'route') {
          // `>` 导航：在当前位置后面连一条到目标场景节点的边，再走上去。
          // 边要落在 `sop.yaml` 里 —— 录过的动作下次不用再画。
          const from = opts.currentStepId()
          if (!s.targetStepId || !from) return false
          await routeTo(sid, from, s.targetStepId)
        } else if (item.kind === 'send_command') {
          // `/send` 选中一条已存指令：正文在 `__title` 里，发送即可。
          const content = String(titleText ?? '').trim()
          if (!content) throw new Error('指令内容不能为空')
          opts.onSendText?.(content)
        } else if (item.kind === 'switch_mode') {
          if (!s.modeId) return false
          // 存节点 + 走上去：切模式、写切换记录、播报 get_mode 全由
          // `SwitchModeExecutor` 做，不该再单独 PATCH /live 一遍。
          await advance(sid, await saveNode(true, {
            type: 'switch_mode',
            title: s.modeLabel ?? s.modeId,
            config: { mode_id: s.modeId },
          }))
        } else {
          // prune / scene：存节点 + 走上去，实际动作由各自的执行器做。
          // `scene` / `prune` 不需要 config（`prune` 删哪些是固定的、`scene`
          // 只有标题），`__title` 已经进了 `title`，别把表单残留塞进 config。
          const nodeTitle = String(titleText ?? '').trim()
          if (!nodeTitle) {
            throw new Error('节点标题不能为空')
          }
          await advance(sid, await saveNode(true, {
            type: item.nodeType!,
            title: nodeTitle,
            config: {},
          }))
        }
      } else if (t) {
        if (withNode) {
          // 存节点 + 走上去：`tool_call` 节点由流程执行器执行，和手点卡片同一条路
          await advance(sid, await saveNode(true, {
            type: 'tool_call',
            title: t.chinese_name || t.tool,
            config: { tool: t.tool, params },
          }))
        } else {
          await runTool(sid, t.tool, params)
        }
      }
      opts.onDone?.()
      return true
    } catch (e) {
      console.error('Failed to submit quick action:', e)
      return false
    } finally {
      busy.value = false
    }
  }

  return { values, busy, init, setField, submit }
}
