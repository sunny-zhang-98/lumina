/**
 * SOP 流程的运行态 + 编辑器开关 —— 会话级的全局状态。
 *
 * **SOP 即流**：一张图就是一份 `sop.yaml`，会话通过 `sop_name` 绑定它。
 * - 编辑器打开的是**会话绑定的那份 SOP**
 * - 没有「启动流程」这个动作了：`POST /api/sessions` 带 `sop_name` 时，
 *   后端已经把会话起点（SOP 的 `entry`）写好了
 *
 * 两条职责：
 * - 编辑器：`f` 或点按钮打开弹窗画当前 SOP 的流
 * - 运行态：拉 `/api/flows/state/:sid`，停在 user_talk 节点时给出下游卡片
 *
 * 用 store 而不是单例 composable：任何组件（`FlowBar` / `ControlPanel` /
 * `InputBox`）直接 `useFlowStore()` 就能读，不用谁来「先创建一次」。
 * 依赖（会话 id、模式同步回调）同样走 `init(deps)`，和 `useChatSession` 一致。
 */
import { defineStore } from 'pinia'
import { computed, ref, watch } from 'vue'
import { ElMessage } from 'element-plus'
import { useCommands, cmd } from '@/composables/useCommands'
import { useModal } from '@/composables/useModalScope'
import { bus } from '@/api/bus'
import * as flowApi from '@/api/flow'
import type { FlowChoice, FlowRuntimeState, SceneOp } from '@/api/flow'

/** 推进后隔多久重新拉状态：执行器是异步跑的，立刻拉会拿到旧位置。 */
const REFRESH_DELAY = 300

export interface FlowStoreDeps {
  /** 当前会话 id（`null` = 还没有会话）。 */
  sessionId: () => string | null
  /** 流程里的「切模式」节点改了会话模式后，通知外面同步一次。 */
  syncLiveMode: (sid: string) => void
}

const SCENE_OP_LABEL: Record<SceneOp, string> = {
  push: '压入场景',
  pop: '弹出场景',
  replace: '替换场景',
  reset: '重置场景',
}

export const useFlowStore = defineStore('flow', () => {
  /** 外部依赖由 `ChatView` 挂载时塞进来一次（同 `useChatSession`）。 */
  let deps: FlowStoreDeps | null = null
  /** 注册 / 副作用只做一次（store 只建一次，但 `init` 可能被调多次）。 */
  let started = false

  /** 流程编排弹窗。 */
  const showDialog = ref(false)
  /**
   * 对话页是不是「在台上」（KeepAlive 下切换路由不销毁）。
   *
   * 本 store 注册的 `chat.openFlow` 是全局的，切到别的页面后组件还在、
   * 注册没撤，不判这一条的话在 /sops 按 `f` 也会弹流程编排。
   * 由 `ChatView` 在 `onActivated` / `onDeactivated` 里同步。
   */
  const pageActive = ref(false)
  /** 当前会话的流程运行态。 */
  const flowState = ref<FlowRuntimeState | null>(null)
  /**
   * 待选「轮次」：流程真的又往前走了一步才 +1。
   *
   * 为什么不能只比卡片内容：用户点完卡片，流程可能转一圈又停在**同一个**节点、
   * 给出**同一批**卡片。那时内容和上一次一字不差，界面上跟「什么都没发生」
   * 长得一模一样，用户不知道刚刚那一下成没成。
   *
   * 判据用 `history` 末条 frame 的 id —— 推进一步就多一条，重复拉同一批状态
   * 则不变。
   */
  const choiceEpoch = ref(0)

  /** 当前是否停在某个 user_talk 节点（决定要不要显示卡片）。 */
  const flowChoices = computed<FlowChoice[]>(() =>
    flowState.value?.current_step ? (flowState.value.choices ?? []) : [],
  )

  /**
   * 当前节点在等用户补一句话吗？
   *
   * 判据全在前端：节点是 `send_command` 且 `config.attach_input === true`。
   * 后端**没有**「等待中」这个状态可查 —— 文件里写着就是等着，刷新重算一遍就有，
   * 也就不存在「状态和文件对不上」这种事。
   */
  const awaitingInput = computed<FlowRuntimeState['current_step'] | null>(() => {
    const cur = flowState.value?.current_step
    if (!cur || cur.type !== 'send_command') return null
    return cur.config?.attach_input === true ? cur : null
  })

  /**
   * 停在中间节点（`send_command` / `switch_mode`）却说不出为什么没卡片时，
   * 给一句能看懂的话。没有这个，界面就是「什么都没了」，跟卡死没区别。
   */
  const flowHint = computed<string | null>(() => {
    const st = flowState.value
    const cur = st?.current_step
    if (!cur) return null
    const n = st?.choices?.length ?? 0
    if (n > 0) return null
    // 有落库的错误：直接说是哪一步失败了。这比下面那些推测都准。
    if (st?.error) {
      return `流程推进失败：「${cur.title || cur.type}」—— ${st.error}`
    }
    // 在等用户填一句话：输入框本身已经说明了，不用再叠一句「什么都不许点」。
    if (awaitingInput.value) return null
    // 停在非 user_talk：流程没推到底，通常是上游还卡着（比如发指令那轮还没跑完）。
    if (cur.type !== 'user_talk') {
      return `流程停在「${cur.title || cur.type}」（${cur.type}），它不会等用户输入。`
    }
    return null
  })

  const sessionId = (): string | null => deps?.sessionId() ?? null

  function notifyLiveMode(sid: string): void {
    deps?.syncLiveMode(sid)
  }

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

  /**
   * 等流程停在下一个「该用户出手」的地方。
   *
   * 两个停点：`user_talk`（点卡片）和 `attach_input` 的 `send_command`（填一句话）。
   * `switch_mode` 之类的中间节点不该停手，否则界面会卡在一个没啥可做的节点上。
   */
  async function waitForStop(sid: string): Promise<void> {
    for (let i = 0; i < 33; i++) {
      await new Promise(r => setTimeout(r, REFRESH_DELAY))
      await refreshFlowState(sid)
      const cur = flowState.value?.current_step
      // 没有任何当前位置 = 流走完了（或会话没绑 SOP），也没有更多可等。
      if (!cur) return
      if (cur.type === 'user_talk' || awaitingInput.value) return
    }
  }

  /**
   * 用户点下游卡片 → 推进到那个节点。
   *
   * 推进是后端 `tokio::spawn` 里跑的，点完立刻返回。之后可能连着走好几步
   * （比如 `send_command` 发完指令 → `switch_mode` 切模式），一路上都**不会**
   * 停在 `target` 那个节点上。
   *
   * 所以这里等的是「停在了一个有出口的 user_talk 节点」—— 那才是给用户下一步
   * 提示的地方。等 target 会永远等不到，界面就卡在中间节点上。
   */
  async function pickChoice(c: FlowChoice, sid: string | null): Promise<void> {
    if (!sid) return
    try {
      await flowApi.nextStep(sid, c.target_step_id)
    } catch (e) {
      console.error('Failed to advance flow:', e)
      window.alert(`推进流程失败：${e instanceof Error ? e.message : String(e)}`)
      return
    }
    await waitForStop(sid)
  }

  /** 用户填完「等输入」节点要的那句话 → 交给后端拼进本轮指令并继续。 */
  async function submitInput(text: string, sid: string | null): Promise<void> {
    const t = text.trim()
    if (!sid || !t) return
    try {
      await flowApi.submitFlowInput(sid, t)
    } catch (e) {
      console.error('Failed to submit flow input:', e)
      return
    }
    await waitForStop(sid)
  }

  /** 栈操作的公共收尾：报错 + 重拉状态。 */
  async function afterStackOp(
    sid: string | null,
    p: Promise<{ ok: boolean }>,
    label: string,
  ): Promise<void> {
    if (!sid) return
    try {
      await p
    } catch (e) {
      ElMessage.error(`${label}失败：${e instanceof Error ? e.message : String(e)}`)
      return
    }
    await waitForStop(sid)
    await refreshFlowState(sid)
  }

  /**
   * 场景栈操作。四种只有 `op` 不同，收尾完全一样。
   * `scene` 只有 `pop` 可空 —— 目标就是栈里下一层。
   */
  async function sceneStackOp(
    op: SceneOp,
    scene: string | null,
    sid: string | null,
  ): Promise<void> {
    if (!sid) return
    if (op !== 'pop' && !scene) return
    await afterStackOp(sid, flowApi.sceneOp(sid, op, scene ?? undefined), SCENE_OP_LABEL[op])
  }

  /**
   * 改当前节点的显示名。
   *
   * 只写 `title`（后端 `PATCH /api/sops/{name}/nodes/{id}`），不动流程走向。
   * 写完重拉 `flow_state` —— 链和待选卡片上显示的是同一份数据里的标题。
   */
  async function renameNode(
    sopName: string | null,
    nodeId: string,
    title: string,
  ): Promise<void> {
    const t = title.trim()
    if (!sopName || !nodeId || !t) return
    try {
      await flowApi.renameNode(sopName, nodeId, t)
    } catch (e) {
      console.error('Failed to rename node:', e)
      ElMessage.error(`改名失败：${e instanceof Error ? e.message : String(e)}`)
      return
    }
    await refreshFlowState(sessionId())
  }

  /**
   * 等流程真的停在某个节点上。
   *
   * 靠 `flow_state` 广播（`onFlowState` → `refreshFlowState`），**不轮询**：
   * 推进是后端 `tokio::spawn` 里跑的，轮询既慢又白费请求。
   *
   * 超时 5 秒：走上去这一步通常是立即的（`user_talk` 是安全停点），等不到
   * 多半是上游失败了，那时候 reject 让调用方别继续发消息。
   */
  function waitForNode(nodeId: string): Promise<void> {
    if (flowState.value?.current_step?.id === nodeId) return Promise.resolve()
    return new Promise<void>((resolve, reject) => {
      let done = false
      const stop = watch(
        () => flowState.value?.current_step?.id,
        id => {
          if (done || id !== nodeId) return
          done = true
          stop()
          resolve()
        },
      )
      setTimeout(() => {
        if (done) return
        done = true
        stop()
        reject(new Error(`流程没有停在节点 ${nodeId} 上`))
      }, 5000)
    })
  }

  /**
   * 接线：命令、Esc 弹窗、广播订阅、会话 id 监听。
   *
   * 只在第一次调时生效 —— 后面的调用把 deps 换成新的（例如另一处组件传进来的）。
   */
  function init(d: FlowStoreDeps): void {
    deps = d
    if (started) return
    started = true

    // 流程又往前走了一步才 +1：`history` 末条 frame 的 id 变了。
    watch(
      () => {
        const h = flowState.value?.history
        return h?.length ? String(h[h.length - 1]?.id ?? '') : ''
      },
      (now, before) => {
        // 首次（before === undefined）不 +1：那是「进来就有待选」，不是「又变了一次」
        if (before !== undefined && now !== before) choiceEpoch.value++
      },
    )

    useModal(showDialog, { id: 'flow.escape', desc: '关闭流程编排' })
    const { register } = useCommands()
    register(
      cmd('chat.openFlow', ['f'], 'chat', '编辑当前 SOP 的流程')(
        () => pageActive.value && !showDialog.value,
        () => {
          showDialog.value = true
        },
      ),
    )

    /** 后端流程状态变了（走到新节点 / 结束）→ 重拉完整状态。 */
    const onFlowState = (f: { session_id: string; state: unknown }): void => {
      if (f.session_id !== sessionId()) return
      // 后端推进失败也会通过这条帧发出来（`{ running: false, error: "..." }`）。
      // 不弹出来的话，用户只会看到「界面卡住不动」，完全不知道为什么。
      const err = (f.state as { error?: string } | null)?.error
      if (err) {
        ElMessage.error(`流程推进失败：${err}`)
        return
      }
      void refreshFlowState(f.session_id)
      // 流程里的「切模式」节点改的是后端的会话模式，外面那份 `modeId` 不会自己变。
      // 借这个「有变化」的信号顺带同步一次。
      notifyLiveMode(f.session_id)
    }
    // 广播只当「有变化」的信号：choices 等字段还得从接口取全。
    bus.on('flow_state', onFlowState)

    // 流程状态跟着会话走：挂载那一刻 sessionId 可能还是 null（异步赋值）。
    watch(() => sessionId(), sid => { if (sid) void refreshFlowState(sid) }, { immediate: true })
  }

  return {
    // 状态
    showDialog,
    pageActive,
    flowState,
    flowChoices,
    awaitingInput,
    choiceEpoch,
    flowHint,
    // 动作
    init,
    refreshFlowState,
    pickChoice,
    submitInput,
    waitForNode,
    renameNode,
    sceneStackOp,
  }
})
