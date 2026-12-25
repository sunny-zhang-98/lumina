/**
 * SOP 流程的运行态 + 编辑器开关 —— 从 ChatView 抽出来的整套流程逻辑。
 *
 * **SOP 即流**：一张图就是一份 `sop.yaml`，会话通过 `sop_name` 绑定它。
 * - 编辑器打开的是**会话绑定的那份 SOP**
 * - 没有「启动流程」这个动作了：`POST /api/sessions` 带 `sop_name` 时，
 *   后端已经把会话起点（SOP 的 `entry`）写好了
 *
 * 两条职责：
 * - 编辑器：`f` 或点按钮打开弹窗画当前 SOP 的流
 * - 运行态：拉 `/api/flows/state/:sid`，停在 user_talk 节点时给出下游卡片
 */
import { computed, reactive, toRef, watch } from 'vue'
import { ElMessage } from 'element-plus'
import { useCommands, cmd } from '@/composables/useCommands'
import { useModal } from '@/composables/useModalScope'
import { bus } from '@/api/bus'
import * as flowApi from '@/api/flow'
import type { FlowChoice, FlowRuntimeState } from '@/api/flow'

/** 推进后隔多久重新拉状态：执行器是异步跑的，立刻拉会拿到旧位置。 */
const REFRESH_DELAY = 300

/**
 * 全局单例：`s` 只建一次，命令 / 弹窗副作用也只做一次。
 *
 * 流程状态本来就是**会话级全局**的（同一时刻只有一份），多个组件（ChatView /
 * 输入区的 FlowBar）都要读它。每次调用都新建的话各拿各的副本就不同步；
 * 每次调用都 `register` 会因重复 id 报错。
 */
let singleton: ReturnType<typeof createFlowEditor> | null = null

export type FlowEditor = ReturnType<typeof createFlowEditor>

export interface FlowEditorDeps {
  /** 当前会话 id（`null` = 还没有会话）。 */
  sessionId: () => string | null
  /** 流程里的「切模式」节点改了会话模式后，通知外面同步一次。 */
  syncLiveMode: (sid: string) => void
}

export function useFlowEditor(deps: FlowEditorDeps) {
  if (!singleton) singleton = createFlowEditor(deps)
  return singleton
}

/** 读已有的单例（不再创建）——给只读 flow 状态的子组件用。 */
export function getFlowEditor(): FlowEditor | null {
  return singleton
}

function createFlowEditor(deps: FlowEditorDeps) {
  const { register } = useCommands()

  interface S {
    /** 流程编排弹窗。 */
    showDialog: boolean
    /** 当前会话的流程运行态。 */
    flowState: FlowRuntimeState | null
    /** 当前是否停在某个 user_talk 节点（决定要不要显示卡片）。 */
    flowChoices: FlowChoice[]
    /**
     * 当前节点在等用户补一句话吗？
     *
     * 判据全在前端：节点是 `send_command` 且 `config.attach_input === true`。
     * 后端**没有**「等待中」这个状态可查 —— 文件里写着就是等着，刷新重算一遍就有，
     * 也就不存在「状态和文件对不上」这种事。
     */
    awaitingInput: FlowRuntimeState['current_step'] | null
    /**
     * 待选「轮次」：流程真的又往前走了一步才 +1。
     *
     * 为什么不能只比卡片内容：用户点完卡片，流程可能转一圈又停在**同一个**节点、
     * 给出**同一批**卡片。那时内容和上一次一字不差，界面上跟「什么都没发生」
     * 长得一模一样，用户不知道刚刚那一下成没成。
     *
     * 判据用 `history` 末条 frame 的 id —— 推进一步就多一条，重复拉同一批状态
     * 则不变（`pickChoice` 里那 33 次轮询不会让它抖）。
     */
    choiceEpoch: number
    /**
     * 停在中间节点（`send_command` / `switch_mode`）却说不出为什么没卡片时，
     * 给一句能看懂的话。没有这个，界面就是「什么都没了」，跟卡死没区别。
     *
     * 「走到底」不在这里报：无下游时流程停在原地，`user_talk` 也返回 null ——
     * 这就是它的正常结束态，没有「回到起点」卡片（要重来走 `/` 面板的那一项）。
     */
    flowHint: string | null

    refreshFlowState(sid: string | null): Promise<void>
    pickChoice(c: FlowChoice, sid: string | null): Promise<void>
    submitInput(text: string, sid: string | null): Promise<void>
    /** 等流程真的停在这个节点上（靠 WS 的 `flow_state` 广播，不轮询）。 */
    waitForNode(nodeId: string): Promise<void>
    /**
     * 改当前节点的显示名。
     *
     * `sopName` 由调用方给（会话绑定的 SOP）。成功后重拉一次 `flow_state`：
     * 链、待选卡片、当前节点标题都来自它，不刷新界面还显示旧名字。
     */
    renameNode(sopName: string | null, nodeId: string, title: string): Promise<void>
  }

  const s = reactive({
    showDialog: false,
    flowState: null,
    choiceEpoch: 0,
  } as unknown as S)

  s.flowChoices = computed<FlowChoice[]>(() =>
    s.flowState?.current_step ? (s.flowState.choices ?? []) : [],
  ) as unknown as FlowChoice[]

  s.awaitingInput = computed(() => {
    const cur = s.flowState?.current_step
    if (!cur || cur.type !== 'send_command') return null
    return cur.config?.attach_input === true ? cur : null
  }) as unknown as FlowRuntimeState['current_step'] | null

  s.flowHint = computed<string | null>(() => {
    const st = s.flowState
    const cur = st?.current_step
    if (!cur) return null
    const n = st?.choices?.length ?? 0
    if (n > 0) return null
    // 有落库的错误：直接说是哪一步失败了。这比下面那些推测都准。
    if (st?.error) {
      return `流程推进失败：「${cur.title || cur.type}」—— ${st.error}`
    }
    // 在等用户填一句话：输入框本身已经说明了，不用再叠一句「什么都不许点」。
    if (s.awaitingInput) return null
    // 停在非 user_talk：流程没推到底，通常是上游还卡着（比如发指令那轮还没跑完）。
    if (cur.type !== 'user_talk') {
      return `流程停在「${cur.title || cur.type}」（${cur.type}），它不会等用户输入。`
    }
    return null
  }) as unknown as string | null

  watch(
    () => {
      const h = s.flowState?.history
      return h?.length ? String(h[h.length - 1]?.id ?? '') : ''
    },
    (now, before) => {
      // 首次（before === undefined）不 +1：那是「进来就有待选」，不是「又变了一次」
      if (before !== undefined && now !== before) s.choiceEpoch++
    },
  )

  useModal(toRef(s, 'showDialog'), { id: 'flow.escape', desc: '关闭流程编排' })

  register(
    cmd('chat.openFlow', ['f'], 'chat', '编辑当前 SOP 的流程')(
      () => !s.showDialog,
      () => {
        s.showDialog = true
      },
    ),
  )

  s.refreshFlowState = async function (sid: string | null): Promise<void> {
    if (!sid) {
      s.flowState = null
      return
    }
    try {
      s.flowState = await flowApi.getFlowState(sid)
    } catch (e) {
      console.error('Failed to load flow state:', e)
      s.flowState = null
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
      await s.refreshFlowState(sid)
      const cur = s.flowState?.current_step
      // 没有任何当前位置 = 流走完了（或会话没绑 SOP），也没有更多可等。
      if (!cur) return
      if (cur.type === 'user_talk' || s.awaitingInput) return
    }
  }

  /**
   * 用户点下游卡片 → 推进到那个节点。
   *
   * 推进是后端 `tokio::spawn` 里跑的，点完立刻返回。之后可能连着走好几步
   * （比如 `send_command` 发完指令 → `switch_mode` 切模式），一路上都**不会**
   * 停在 `target` 那个节点上。
   *
   * 所以这里轮询的终点不是「到了 target」，而是「停在了一个有出口的 user_talk
   * 节点」—— 那才是给用户下一步提示的地方。等 target 会永远等不到，3 秒后
   * 放弃，界面就卡在中间节点上，看起来像「没反应」。
   */
  s.pickChoice = async function (c: FlowChoice, sid: string | null): Promise<void> {
    if (!sid) return
    try {
      await flowApi.nextStep(sid, c.target_step_id)
    } catch (e) {
      console.error('Failed to advance flow:', e)
      window.alert(`推进流程失败：${e instanceof Error ? e.message : String(e)}`)
      return
    }

    // 每 300ms 看一眼，最多看 10 秒（`send_command` 要跑一整轮，可能几十秒，
    // 所以不指望这里能等到 —— 真正的通知靠 WS 推的 `flow_state` 帧，
    // 这里只是兜底，让「走完一小段就停住」的情况能及时反映出来）。
    await waitForStop(sid)
  }

  /** 用户填完「等输入」节点要的那句话 → 交给后端拼进本轮指令并继续。 */
  s.submitInput = async function (text: string, sid: string | null): Promise<void> {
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

  /**
   * 改当前节点的显示名。
   *
   * 只写 `title`（后端 `PATCH /api/sops/{name}/nodes/{id}`），不动流程走向。
   * 写完重拉 `flow_state` —— 链和待选卡片上显示的是同一份数据里的标题。
   */
  s.renameNode = async function (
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
    await s.refreshFlowState(deps.sessionId())
  }

  /** 后端流程状态变了（走到新节点 / 结束）→ 重拉完整状态。 */
  function onFlowState(f: { session_id: string; state: unknown }): void {
    if (f.session_id !== deps.sessionId()) return
    // 后端推进失败也会通过这条帧发出来（`{ running: false, error: "..." }`）。
    // 不弹出来的话，用户只会看到「界面卡住不动」，完全不知道为什么。
    const err = (f.state as { error?: string } | null)?.error
    if (err) {
      ElMessage.error(`流程推进失败：${err}`)
      return
    }
    void s.refreshFlowState(f.session_id)
    // 流程里的「切模式」节点改的是后端的会话模式，外面那份 `modeId` 不会自己变。
    // 借这个「有变化」的信号顺带同步一次 —— 否则界面上模式名一直停着不动。
    deps.syncLiveMode(f.session_id)
  }
  // 广播只当「有变化」的信号：choices 等字段还得从接口取全。
  bus.on('flow_state', onFlowState)

  /** 流程状态跟着会话走：挂载那一刻 sessionId 可能还是 null（异步赋值）。 */
  watch(deps.sessionId, sid => { if (sid) void s.refreshFlowState(sid) }, { immediate: true })

  /**
   * 等流程真的停在某个节点上。
   *
   * 靠 `flow_state` 广播（`onFlowState` → `refreshFlowState`），**不轮询**：
   * 推进是后端 `tokio::spawn` 里跑的，轮询既慢又白费请求。广播到的那一帧
   * 里 `current_step.id` 对上了就是到了。
   *
   * 超时 5 秒：走上去这一步通常是立即的（`user_talk` 是安全停点），等不到
   * 多半是上游失败了，那时候 reject 让调用方别继续发消息。
   */
  s.waitForNode = function (nodeId: string): Promise<void> {
    if (s.flowState?.current_step?.id === nodeId) return Promise.resolve()
    return new Promise<void>((resolve, reject) => {
      let done = false
      const stop = watch(
        () => s.flowState?.current_step?.id,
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

  return s
}
