/**
 * 当前会话：加载 / 切换 / 新建 / 删除，以及「这条会话长什么样」的那一整份状态。
 *
 * **Pinia setup store**（`defineStore('session', ...)`）：会话 id、SOP 绑定、分支、
 * 窗口、token 用量、运行态开关（thinking / model / mode）都在这里。它们共享
 * 同一条生命周期 —— **换会话就是整份替换**，任何一项忘掉重置，都会把上一条会话的
 * 画法带到下一条头上（`newSession` 里那一串赋值就是在还这笔债）。
 *
 * 用的是 store 而不是 composable，是因为它要跨 7 个组件共读（`useSessionStore()`
 * 直接调，不用 provide/inject），而 store 会把 ref 自动解包，所以外面照旧写
 * `s.sessionId` / `s.sessionId = x`，不带 `.value`。
 *
 * ## 兄弟 composable 的接线
 *
 * 有两件事发生在「会话加载完之后」，但它们的实现不在这个文件里：
 * 滚动位置（`useChatScroll`）、工具预览兜底（`ChatView` 的 `refetchPreviews`）。
 * 所以它们以回调的形式从外面传进来（`init(deps)`，由 `ChatView` 挂载时调一次），
 * 而不是在这里 import —— 那样会绕成环（`useFlowEditor` 又依赖 sessionId）。
 *
 * ## 谁写什么
 *
 * - 这里写：`sessionId` / `sessionSopName` / 用量 / 窗口 / 分支 / live 开关。
 * - 外面写：`messages`（加载完由这里回调 `markAction` 交给它）、`allTools`（用它归一
 *   工具名）、`showThinking` / `selectedModelId`（live 开关的两个字段，加载后回填）。
 */
import { computed, markRaw, ref, watch } from 'vue'
import { defineStore } from 'pinia'
import {
  createBranch,
  createSession,
  EMPTY_USAGE,
  fetchContextTokens,
  fetchSession,
  fetchTools,
  listBranches,
  setActiveBranch,
  setMessageAction,
  setSessionLive,
  setTrustLevel,
  setWindows,
  setWorkspaceRoot,
  type Branch,
  type DbMessage,
  type Message as UiMessage,
  type MessageAction,
  type Provider,
  type SessionLive,
  type TokenUsage,
  type ToolDef,
  type TrustSpec,
} from '@/api/chat'
import { ChatSessions } from '@/api/chatSessions'
import { runStateToMessages } from '@/api/runStateToMessage'
import { getSop } from '@/api/flow'
import { toUiMessages } from '@/utils/messageShape'
import { ElMessage } from 'element-plus'

/** 用户没表过态时的档位。与后端 `trust::DEFAULT_LEVEL` 对齐。 */
const DEFAULT_TRUST_LEVEL = 3

export interface UseChatSessionDeps {
  /** 给一条消息打/清标记后，先在本地反映一次（列表不等往返）。 */
  markAction: (messageId: string, action: MessageAction | null) => void
  /** 重载前抓锚点 / 重载后恢复（`useChatScroll`）。 */
  captureAnchor: () => void
  restoreScroll: () => void
  /** 换到**别的**会话时强制吸底（同会话重载不吸，免得把正在看历史的人拽走）。 */
  scrollToBottom: (force?: boolean) => void
  /** 加载完补取历史里缺的预览（旧数据的兜底）。 */
  refetchPreviews: () => void
  /** 流程接手后同步 ChatView。 */
  onFlowChanged: (sid: string) => void
  /** 把一句话交给「等输入」的流程节点。 */
  submitFlowInput: (text: string) => Promise<void>
}

export const useChatSession = defineStore('session', () => {
  /**
   * 外部依赖（滚动 / 审批预览 / 本地标记）由 `ChatView` 挂载时塞进来一次 ——
   * setup store 不收参数，而这些是回调不是数据，所以不进 state。
   */
  let deps!: UseChatSessionDeps
  function init(d: UseChatSessionDeps): void {
    deps = d
  }

  const sessionId = ref<string | null>(null)
  /** 多会话运行时表（谁在跑、谁在等审批）。`markRaw`：它自己内部就是响应式的。 */
  const chatSessions = markRaw(new ChatSessions())
  /** 当前全部工具 —— `toUiMessages` 要用它把 API 名还原成内部名。 */
  const allTools = ref<ToolDef[]>([])
  const sessionSopName = ref<string | null>(null)
  const sessionSopTitle = ref<string | null>(null)
  const sopMetaTools = ref(false)
  const workspaceRoot = ref<string | null>(null)
  const modeId = ref<string | null>(null)
  const isStreaming = computed<boolean>(() => {
    if (!sessionId.value) return false
    const phase = chatSessions.get(sessionId.value).run.phase
    return phase === 'streaming' || phase === 'awaiting_approval'
  })
  const sessionUsage = ref<TokenUsage>({ ...EMPTY_USAGE })
  const trustLevel = ref(DEFAULT_TRUST_LEVEL)
  const loadingSession = ref(false)
  const creatingSession = ref(false)
  const activeBranchId = ref<string | null>(null)
  const branches = ref<Branch[]>([])
  const branchLabels = ref<Record<string, string>>({})
  const winFrom = ref(0)
  const winSummarize = ref(0)
  const contextTokens = ref<number | null>(null)
  const contextMessages = ref<DbMessage[]>([])
  const restoring = ref(false)
  const messages = ref<UiMessage[]>([])
  const showThinking = ref(false)
  const selectedModelId = ref('')
  const localRunError = ref<string | null>(null)
  const trustLevels = ref<TrustSpec[]>([])
  const providers = ref<Provider[]>([])
  const sessionBindings = ref<Record<string, string>>({})

  /**
   * 正在跑的这一轮投影出来的 assistant 消息，挂在 `messages` 尾部。
   *
   * 是一组而不是一条：一轮里工具往返几次就有几条，前面的不能被清掉。
   */
  const streamingMessages = computed<UiMessage[]>(() => {
    if (!sessionId.value) return []
    return runStateToMessages(chatSessions.get(sessionId.value).run)
  })

  /** `messages` + 正在生成的那些。渲染用这个，不再直接渲染 `messages`。 */
  const visibleMessages = computed<UiMessage[]>(() => {
    const live = streamingMessages.value
    if (live.length === 0) return messages.value
    // 重连重放时可能已经在 `messages` 里了，别画两条
    const fresh = live.filter(m => !messages.value.some(x => x.id === m.id))
    if (fresh.length === 0) return messages.value
    return [...messages.value, ...fresh]
  })

  /**
   * 本轮报错文案。
   *
   * 先看本地那条：它是更具体的原因（后端 HTTP 状态与文案原样透传），
   * 比泛泛的 WS 错误有用。
   */
  const runError = computed<string | null>(() => {
    if (localRunError.value) return localRunError.value
    if (!sessionId.value) return null
    // 直接看 `error` 有没有值，不依赖 `phase` —— `done` 等后续事件都可能改 phase
    return chatSessions.get(sessionId.value).run.error
  })

  /** 本轮错误里需要引导用户去修的那类。其余错误只显示文案，不给入口。 */
  const errorAction = computed<{ label: string; to: string } | null>(() => {
    if (localRunError.value) return null
    const code = sessionId.value ? chatSessions.get(sessionId.value).run.errorCode : null
    if (code === 'api_key') return { label: '去配置 API Key', to: '/settings/providers' }
    if (code === 'model_config') return { label: '检查模型设置', to: '/settings/providers' }
    return null
  })

  function isRestoring(): boolean {
    return restoring.value
  }

  /**
   * 加载会话时重算累计消耗。
   *
   * 用**求和**而不是信后端某个计数字段：用量是每条消息的属性，求和不会和明细
   * 对不上。换会话时必须重算，否则上一个会话的账会挂到新的头上。
   */
  function usageOf(msgs: DbMessage[]): TokenUsage {
    return msgs.reduce<TokenUsage>(
      (acc, m) => ({
        input_tokens: acc.input_tokens + (m.input_tokens ?? 0),
        output_tokens: acc.output_tokens + (m.output_tokens ?? 0),
        cache_read_input_tokens: acc.cache_read_input_tokens + (m.cache_read_input_tokens ?? 0),
        cache_creation_input_tokens:
          acc.cache_creation_input_tokens + (m.cache_creation_input_tokens ?? 0),
      }),
      { ...EMPTY_USAGE },
    )
  }

  /** 拉上下文 token 估算（受窗口 + 标记影响）。失败静默，保持旧值。 */
  async function refreshContextTokens(): Promise<void> {
    if (!sessionId.value) {
      contextTokens.value = null
      return
    }
    try {
      const r = await fetchContextTokens(sessionId.value)
      contextTokens.value = r.total
    } catch (e) {
      console.error('Failed to fetch context tokens:', e)
    }
  }

  /**
   * 重取工具表。
   *
   * 工具不是静态的：插件在页面加载之后连上来才会把工具注册进后端 registry，
   * 而 `allTools` 只在挂载时拉过一次。插件上下线、角色面板的选择弹窗打开时
   * 都调这个，否则插件工具永远进不了候选（要刷新整个页面才看得到）。
   *
   * 失败时**保留**旧列表：候选宁可少几个，也不该在用户正要挑工具时整片消失。
   */
  async function refreshTools(): Promise<void> {
    try {
      allTools.value = await fetchTools()
    } catch (e) {
      console.error('Failed to refresh tools:', e)
    }
  }

  /** 拉分支列表 + 给每分支算标签（稳定序号，不依赖分叉点消息还在不在）。 */
  async function refreshBranches(): Promise<void> {
    if (!sessionId.value) {
      branches.value = []
      branchLabels.value = {}
      return
    }
    try {
      const r = await listBranches(sessionId.value)
      branches.value = r.branches
      const labels: Record<string, string> = {}
      r.branches.forEach((b, i) => { labels[b.id] = `分支 ${i + 1}` })
      branchLabels.value = labels
    } catch (e) {
      console.error('Failed to list branches:', e)
    }
  }

  /**
   * 把后端此刻的会话模式同步到本地 —— 流程里的「切模式」节点改的就是它。
   * 同步失败只是显示旧值，不影响对话。
   */
  async function syncLiveMode(sid: string): Promise<void> {
    try {
      const detail = await fetchSession(sid)
      modeId.value = detail.live?.mode_id ?? null
    } catch (e) {
      console.warn('同步工作模式失败:', e)
    }
  }

  /**
   * 把 live 开关推给后端。失败只提示，不回滚本地值 —— 下次改动会再试一次。
   *
   * 加载 / 从 URL 恢复期间的回填不是用户操作，推回去纯属自己打自己。
   */
  async function pushLive(patch: Partial<SessionLive>): Promise<void> {
    if (!sessionId.value || loadingSession.value) return
    try {
      await setSessionLive(sessionId.value, patch)
    } catch (e) {
      console.warn('会话实时开关同步失败', e)
    }
  }

  /** 换档位。只影响**下一轮**（本轮上限在开流时定死了），顺手落库。 */
  function changeTrustLevel(level: number): void {
    trustLevel.value = level
    if (sessionId.value) {
      setTrustLevel(sessionId.value, level).catch(e =>
        console.error('Failed to persist trust level:', e),
      )
    }
  }

  /** 工作目录改了就推。`null` 也要推（那是「清空」），所以不判空。 */
  function pushWorkspaceRoot(): void {
    if (!sessionId.value || loadingSession.value) return
    setWorkspaceRoot(sessionId.value, workspaceRoot.value ?? null).catch(e =>
      console.warn('保存工作目录失败:', e),
    )
  }

  /**
   * 切到某个会话（同一个会话的重载也走这里）。
   *
   * 返回是否真的切过去了 —— `restoreFromUrl` 靠它决定要不要把失效的 id
   * 从 URL 里清掉。
   */
  async function selectSession(sid: string): Promise<boolean> {
    // 同一个会话的重载（标标记 / 切分支 / 外部落消息）不该把用户拽到底部，
    // 也不该重置吸底开关 —— 换成别的会话才重新开始，直接吸底。
    const sameSession = sessionId.value === sid
    if (sameSession) deps.captureAnchor()
    loadingSession.value = true
    try {
      const detail = await fetchSession(sid)
      // 同一接口的另一份视图：`view=context` 走的就是后端 `render_messages`
      // （真喂 LLM 的那份），返回完整的 Message，前端直接画。
      const ctxDetail = await fetchSession(sid, 'context').catch(() => null)
      // 拿到数据再认账：加载失败（会话没了）就不该把它记成当前会话。
      // 未读/角标靠 active 判定，切过来即清未读。
      chatSessions.setActive(sid)
      sessionId.value = detail.session.id
      // SOP 绑定跟着会话走。
      sessionSopName.value = detail.session.sop_name ?? null
      activeBranchId.value = detail.session.active_branch_id ?? null
      winFrom.value = detail.session.win_from
      winSummarize.value = detail.session.win_summarize
      // 实例绑定跟着会话走 —— 不重置的话，切过来会带着上一个会话的绑定显示
      sessionBindings.value = detail.plugin_bindings ?? {}
      // 信任度跟着会话走：不重置会带着上一个会话的档位显示，
      // 而控件又会照它去写。
      trustLevel.value = detail.trust_level ?? DEFAULT_TRUST_LEVEL
      // 实时开关存在后端内存里，刷新页面靠它恢复 —— 不回填的话，
      // 用户改完工作模式一刷新就「回去了」，而服务端其实还开着。
      // `null` 与「没覆盖」是同一个意思，不要抹平成空字符串。
      modeId.value = detail.live?.mode_id ?? null
      showThinking.value = detail.live?.thinking ?? showThinking.value
      if (detail.live?.model_id) selectedModelId.value = detail.live.model_id
      // 工作目录同样不能抹平 null：`null` 就是「没设」，工具要因此不可用。
      workspaceRoot.value = detail.workspace_root ?? null
      // 头部标题和「元工具是否开启」都要从 SOP 本体拿：列表接口只有 title，
      // 没有 meta_tools。读失败就退回「用名字显示 / 当作没开元工具」。
      if (sessionSopName.value) {
        const name = sessionSopName.value
        getSop(name)
          .then(d => {
            // 期间用户可能又切走了，别把结果写到新会话头上。
            if (sessionSopName.value !== name) return
            sessionSopTitle.value = d.spec?.title ?? null
            sopMetaTools.value = d.spec?.meta_tools ?? false
          })
          .catch(e => console.warn('读取 SOP 详情失败:', e))
      } else {
        sessionSopTitle.value = null
        sopMetaTools.value = false
      }
      // 库里存的是**传输层行布局**（tool_result 单独成行、工具名是 API 名），
      // 不能直接当 UI 用 —— 归一后和实时流出的形状一致，审批状态也一并算好。
      messages.value = toUiMessages(detail.messages, allTools.value)
      // 整份列表被换掉了，视口会跳回顶部。分两种情况收尾。
      if (sameSession) {
        deps.restoreScroll()
      } else {
        deps.scrollToBottom(true)
      }
      contextMessages.value = ctxDetail?.messages ?? []
      // 预览不进 DB（历史里只有原始参数），逐个补取回来，异步、失败静默。
      deps.refetchPreviews()
      // 累计消耗从历史里**重新推**，不留着上一个会话的账。
      sessionUsage.value = usageOf(detail.messages)
      // 上下文 token 估算跟着窗口 + 标记走，切会话后重新拉。
      void refreshContextTokens()
      // 分支列表也要跟着会话重拉。
      void refreshBranches()
      return true
    } catch (e) {
      console.error('Failed to load session:', e)
      return false
    } finally {
      loadingSession.value = false
    }
  }

  /**
   * 从创建面板建会话。
   *
   * SOP 即流：`POST /api/sessions` 带 `sop_name` 之后，后端在同一事务里把
   * 会话的起点（SOP 的 `entry`）一起写好了，不需要再单独启动流程。
   */
  async function createAndSelect(
    sopName: string,
    title: string,
    workspaceRootArg: string | null = null,
  ): Promise<void> {
    if (creatingSession.value) return
    creatingSession.value = true
    try {
      const session = await createSession({ sopName, title, workspaceRoot: workspaceRootArg })
      const ok = await selectSession(session.id)
      if (!ok) throw new Error('会话创建后加载失败')
    } catch (e) {
      ElMessage.error(`创建会话失败：${e instanceof Error ? e.message : String(e)}`)
    } finally {
      creatingSession.value = false
    }
  }

  /**
   * 回到「还没建会话」的状态。
   *
   * 每一项都要重置：窗口边界、轮表、分支、用量都属于**那条会话**，
   * 不重置就会带着上一条会话的画法（新会话第一轮被标成「简写止 1」，
   * 而它在库里是 0）。
   */
  function newSession(): void {
    // 旧会话在后台继续跑，运行时状态留在 `chatSessions` 里，切回去还在。
    // 新会话还没 id，active 置空 —— 此后旧会话的动静才会被算成未读。
    chatSessions.setActive(null)
    sessionId.value = null
    sessionSopName.value = null
    sessionSopTitle.value = null
    sopMetaTools.value = false
    trustLevel.value = DEFAULT_TRUST_LEVEL
    modeId.value = null
    workspaceRoot.value = null
    winFrom.value = 0
    winSummarize.value = 0
    contextTokens.value = null
    contextMessages.value = []
    branches.value = []
    branchLabels.value = {}
    activeBranchId.value = null
    sessionUsage.value = { ...EMPTY_USAGE }
    messages.value = []
    // 还没落库的会话没有绑定
    sessionBindings.value = {}
    localRunError.value = null
  }

  // ── 会话级写操作：改完都要重载会话 ────────────────────────────────────────

  /** 给一条消息设标记（null = 清除）。成功后本地更新 + 重载会话。 */
  async function setAction(messageId: string, action: MessageAction | null): Promise<void> {
    if (!sessionId.value) return
    try {
      await setMessageAction(messageId, action)
      // 本地立即反映（列表不等往返）：然后重载会话，让后端重算上下文视图 ——
      // 否则「只看未排除」下标记完，列表不会立即跟着变。
      deps.markAction(messageId, action)
      await selectSession(sessionId.value)
    } catch (e) {
      console.error('Failed to set message action:', e)
    }
  }

  /** 设窗口两个边界。成功后更新本地值（`selectSession` 会按新窗口重算上下文）。 */
  async function setWindowBounds(from: number, summarize: number): Promise<void> {
    if (!sessionId.value) return
    try {
      await setWindows(sessionId.value, from, summarize)
      winFrom.value = from
      winSummarize.value = summarize
      await selectSession(sessionId.value)
    } catch (e) {
      console.error('Failed to set windows:', e)
    }
  }

  /** 从一条消息分叉出新分支并切过去。 */
  async function fork(messageId: string): Promise<void> {
    if (!sessionId.value) return
    try {
      await createBranch(sessionId.value, messageId)
      await selectSession(sessionId.value)
    } catch (e) {
      console.error('Failed to fork:', e)
    }
  }

  /** 切换当前分支。 */
  async function switchBranch(branchId: string | null): Promise<void> {
    if (!sessionId.value) return
    try {
      await setActiveBranch(sessionId.value, branchId)
      await selectSession(sessionId.value)
    } catch (e) {
      console.error('Failed to switch branch:', e)
    }
  }

  // live 开关改了立刻推 —— 下一次 LLM call / 工具调用就生效。
  watch(
    () => showThinking.value,
    v => { void pushLive({ thinking: v }) },
  )
  watch(
    () => selectedModelId.value,
    v => { if (v) void pushLive({ model_id: v }) },
  )
  watch(() => workspaceRoot.value, () => pushWorkspaceRoot())
  // 工作模式只能由流程推（用户切换走 `onModePick` 自己推），所以这里不挂 watch。

  /** 标记「正在恢复」，恢复期间不往 URL 回写、不推 live。 */
  function setRestoring(v: boolean): void {
    restoring.value = v
  }

  function pushMessage(m: UiMessage): void { messages.value.push(m) }
  function onFlowChanged(sid: string): void { deps.onFlowChanged(sid) }
  function setLocalRunError(e: string | null): void { localRunError.value = e }
  function scrollToBottom(force?: boolean): void { deps.scrollToBottom(force) }
  async function submitFlowInput(text: string): Promise<void> { await deps.submitFlowInput(text) }

  return {
    // 状态
    sessionId,
    chatSessions,
    allTools,
    sessionSopName,
    sessionSopTitle,
    sopMetaTools,
    workspaceRoot,
    modeId,
    isStreaming,
    streamingMessages,
    visibleMessages,
    runError,
    errorAction,
    sessionUsage,
    trustLevel,
    loadingSession,
    creatingSession,
    activeBranchId,
    branches,
    branchLabels,
    winFrom,
    winSummarize,
    contextTokens,
    contextMessages,
    messages,
    showThinking,
    selectedModelId,
    trustLevels,
    providers,
    sessionBindings,

    // 动作
    init,
    isRestoring,
    refreshTools,
    refreshContextTokens,
    syncLiveMode,
    pushLive,
    changeTrustLevel,
    selectSession,
    createAndSelect,
    newSession,
    setAction,
    setWindowBounds,
    fork,
    switchBranch,
    setRestoring,
    pushMessage,
    onFlowChanged,
    setLocalRunError,
    scrollToBottom,
    submitFlowInput,
  }
})
