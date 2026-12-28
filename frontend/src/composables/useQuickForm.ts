// tool 模式的执行器：参数草稿 + 提交（执行 / 存节点）。
//
// 分支：
//   - `:` 工具：Enter 只执行；Ctrl+Enter 存 `tool_call` 节点再执行
//   - `/send_command`：发一条已存指令（正文在 `__title`）
//   - `>` 场景跳转：调 `POST /api/flows/scene`（replace / push / reset）

import { ref } from 'vue'
import { applyAfter, runTool, type NewNode, type ToolSuggestion } from '../api/quickActions'
import { nextStep, sceneOp } from '../api/flow'
import { listScenes } from '../api/sop'
import type { SlashItem } from './slashProvider'

interface Options {
  sessionId: () => string | null
  currentStepId: () => string | null
  /** 当前 scene 名。空场景没有 currentStepId，插节点要靠它定位。 */
  currentScene?: () => string | null
  sopName: () => string | null
  onNodeInserted?: () => void
  onDone?: () => void
  /** `/send_command` 确认：把这段文字当作消息发出去。 */
  onSendText?: (content: string) => void
}

export interface QuickSelection {
  tool?: ToolSuggestion | null
  slash?: {
    item: SlashItem
    sceneName?: string
    sceneLabel?: string
    /** `>>` push / `>|` reset / `>` replace（缺省 push，保持旧行为）。 */
    sceneOp?: 'push' | 'replace' | 'reset'
  } | null
}

export function useQuickForm(opts: Options) {
  const values = ref<Record<string, unknown>>({})
  const busy = ref(false)

  function init(sel: QuickSelection): void {
    values.value = sel.tool ? { ...(sel.tool.params ?? {}) } : {}
  }

  function setField(key: string, value: unknown): void {
    values.value = { ...values.value, [key]: value }
  }

  /** 存节点，返回新节点 id（`withNode = false` 时返回 null）。
   *  没有当前节点（空场景）时，插成该 scene 的第一个节点。 */
  async function saveNode(withNode: boolean, n: NewNode): Promise<string | null> {
    if (!withNode) return null
    const sop = opts.sopName()
    const after = opts.currentStepId()
    const scene = opts.currentScene?.() ?? null
    if (!sop || (!after && !scene)) throw new Error('当前会话没有绑 SOP 或节点')
    const { node_id } = await applyAfter(sop, after, n, after ? null : scene)
    opts.onNodeInserted?.()
    return node_id
  }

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
        if (item.kind === 'enter_scene') {
          if (!s.sceneName) return false
          const sop = opts.sopName()
          if (!sop) throw new Error('当前会话没有绑 SOP')
          // 只认已存在的 scene：不存在就报错，不自动新建。
          const scenes = await listScenes(sop)
          const target = scenes.find(x => x.name === s.sceneName)
          if (!target) {
            throw new Error(`场景不存在：${s.sceneName}`)
          }
          if (target.inherit_only) {
            throw new Error(`场景「${s.sceneName}」只允许用于继承，不能入栈`)
          }
          // `>>` push / `>|` reset / `>` replace（缺省 push）
          await sceneOp(sid, s.sceneOp ?? 'push', s.sceneName)
        } else if (item.kind === 'send_command') {
          const content = String(titleText ?? '').trim()
          if (!content) throw new Error('指令内容不能为空')
          opts.onSendText?.(content)
        }
      } else if (t) {
        if (withNode) {
          const nodeId = await saveNode(true, {
            type: 'tool_call',
            title: t.chinese_name || t.tool,
            config: { tool: t.tool, params },
          })
          if (nodeId) await nextStep(sid, nodeId)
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
