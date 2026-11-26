/**
 * 流程编辑 + 运行态 —— 从 ChatView 抽出来的整套流程逻辑。
 *
 * **角色即流**：没有「流程列表」了，一张流挂在角色底下。所以：
 * - 编辑器打开的是**当前角色的流**（需要 `roleId`）
 * - 启动 = 选角色，不再有「启动流程」这个动作
 *
 * 两条职责：
 * - 编辑器：`f` 或点按钮打开弹窗画当前角色的流
 * - 运行态：拉 `/api/flows/state/:sid`，停在 user_talk 节点时给出下游卡片
 */
import { computed, ref } from 'vue'
import { useCommands } from '@/composables/useCommands'
import { useModal } from '@/composables/useModalScope'
import * as flowApi from '@/api/flow'
import type { FlowChoice, FlowRuntimeState } from '@/api/flow'

/** 推进后隔多久重新拉状态：执行器是异步跑的，立刻拉会拿到旧位置。 */
const REFRESH_DELAY = 300

export function useFlowEditor() {
  const { register } = useCommands()

  /** 流程编排弹窗。 */
  const showDialog = ref(false)
  /** 当前会话的流程运行态。 */
  const flowState = ref<FlowRuntimeState | null>(null)

  /** 当前是否停在某个 user_talk 节点（决定要不要显示卡片）。 */
  const flowChoices = computed<FlowChoice[]>(() =>
    flowState.value?.current_step ? (flowState.value.choices ?? []) : [],
  )

  useModal(showDialog, { id: 'flow.escape', desc: '关闭流程编排' })

  register({
    id: 'chat.openFlow',
    keys: ['f'],
    scope: 'chat',
    desc: '编辑当前角色的流程',
    when: () => !showDialog.value,
    run: () => {
      showDialog.value = true
    },
  })

  async function refreshFlowState(sid: string | null): Promise<void> {
    if (!sid) {
      flowState.value = null
      return
    }
    try {
      flowState.value = await flowApi.getFlowState(sid)
    } catch (e) {
      console.error('Failed to load flow state:', e)
      flowState.value = null
    }
  }

  /** 启动某个角色的流。角色即流，所以路径上是角色 id。 */
  async function startRoleFlow(roleId: string, sid: string | null): Promise<void> {
    if (!sid) return
    try {
      await flowApi.startFlow(roleId, sid)
    } catch (e) {
      // 没配 start 节点是常态（空图 = 纯对话），不该当成错误弹给用户
      console.warn('未启动角色流程:', e)
      return
    }
    // 后端是 fire-and-forget 推的，推到 user_talk 之前要跑执行器（可能发消息、
    // 跑一整轮 agent loop）。所以不能只刷一次 —— 300ms 时很可能还在半路。
    // 轮询几次，看到当前位置就停。
    for (let i = 0; i < 10; i++) {
      await new Promise(r => setTimeout(r, REFRESH_DELAY))
      await refreshFlowState(sid)
      if (flowState.value?.current_step) return
    }
  }

  /** 用户点下游卡片 → 推进到那个节点。 */
  async function pickChoice(c: FlowChoice, sid: string | null): Promise<void> {
    if (!sid) return
    try {
      await flowApi.nextStep(sid, c.target_step_id)
    } catch (e) {
      console.error('Failed to advance flow:', e)
      window.alert(`推进流程失败：${e instanceof Error ? e.message : String(e)}`)
      return
    }
    // 同 startRoleFlow：推进也是后台跑的，轮询到位置发生变化为止
    for (let i = 0; i < 10; i++) {
      await new Promise(r => setTimeout(r, REFRESH_DELAY))
      await refreshFlowState(sid)
      if (flowState.value?.current_step?.id === c.target_step_id) return
    }
  }

  return {
    showDialog,
    flowState,
    flowChoices,
    refreshFlowState,
    startRoleFlow,
    pickChoice,
  }
}
