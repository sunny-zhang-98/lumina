/**
 * 当前会话：加载 / 切换 / 新建 / 删除，以及「这条会话长什么样」的那一整份状态。
 *
 * 从 `ChatView` 里抽出来的一块：会话 id、SOP 绑定、分支、窗口、轮表、
 * token 用量、运行态开关（thinking / model / mode）都在这里。它们共享同一条
 * 生命周期 —— **换会话就是整份替换**，任何一项忘掉重置，都会把上一条会话的
 * 画法带到下一条头上（`newSession` 里那一串赋值就是在还这笔债）。
 *
 * ## 兄弟 composable 的接线
 *
 * 有三件事发生在「会话加载完之后」，但它们的实现不在这个文件里：
 * 滚动位置（`useChatScroll`）、工具预览兜底（`ChatView` 的 `refetchPreviews`）、
 * 流程状态（`useFlowEditor`）。所以它们以回调的形式从外面传进来，
 * 而不是在这里 import —— 那样会绕成环（`useFlowEditor` 又依赖 sessionId）。
 *
 * ## 谁写什么
 *
 * - 这里写：`sessionId` / `sessionSopName` / 用量 / 窗口 / 分支 / 轮表 / live 开关。
 * - 外面写：`messages`（加载完由这里回调 `onMessages` 交给它）、`allTools`（用它归一
 *   工具名）、`showThinking` / `selectedModelId`（live 开关的两个字段，加载后回填）。
 */
import { reactive, watch } from 'vue'
import {
  createBranch,
  createSession,
  EMPTY_USAGE,
  fetchContextTokens,
  fetchSession,
  fetchSessionTurns,
  listBranches,
  setActiveBranch,
  setMessageAction,
  setMessageActions,
  setSessionLive,
  setTrustLevel,
  setWindows,
  setWorkspaceRoot,
  type Branch,
  type ContextEntry,
  type MessageAction,
  type SessionLive,
  type TokenUsage,
  type ToolDef,
} from '@/api/chat'
import type { ChatSessions } from '@/api/chatSessions'
import { getSop } from '@/api/flow'
import type { Message as UiMessage } from '@/api/chat'
import { toUiMessages } from '@/utils/messageShape'
import { ElMessage } from 'element-plus'

/** 用户没表过态时的档位。与后端 `trust::DEFAULT_LEVEL` 对齐。 */
const DEFAULT_TRUST_LEVEL = 3

export interface UseChatSessionDeps {
  /** 多会话运行时表：切会话要 `setActive`，新建要让 active 归空。 */
  sessions: ChatSessions
  /** 当前全部工具 —— `toUiMessages` 要用它把 API 名还原成内部名。 */
  allTools: () => ToolDef[]
  /** 「回填 live 开关」那两项是外面持有的 refs，加载完要写回去。 */
  showThinking: () => boolean
  setShowThinking: (v: boolean) => void
  selectedModelId: () => string
  setSelectedModelId: (id: string) => void
  /** 历史消息归一完交给外面（`messages` 归 ChatView 所有）。 */
  onMessages: (msgs: UiMessage[]) => void
  /** 会话详情里的实例绑定（插件相关，归 ChatView 的 `sessionBindings`）。 */
  onPluginBindings: (bindings: Record<string, string>) => void
  /** 给一条消息打/清标记后，先在本地反映一次（列表不等往返）。 */
  markAction: (messageId: string, action: MessageAction | null) => void
  /** 重载前抓锚点 / 重载后恢复（`useChatScroll`）。 */
  captureAnchor: () => void
  restoreScroll: () => void
  /** 换到**别的**会话时强制吸底（同会话重载不吸，免得把正在看历史的人拽走）。 */
  scrollToBottom: (force?: boolean) => void
  /** 加载完补取历史里缺的预览（旧数据的兜底）。 */
  refetchPreviews: () => void
}

export function useChatSession(deps: UseChatSessionDeps) {
  interface S {
    sessionId: string | null
    sessionSopName: string | null
    sessionSopTitle: string | null
    sopMetaTools: boolean
    workspaceRoot: string | null
    modeId: string | null
    sessionUsage: TokenUsage
    trustLevel: number
    loadingSession: boolean
    creatingSession: boolean
    activeBranchId: string | null
    branches: Branch[]
    branchLabels: Record<string, string>
    winFrom: number
    winSummarize: number
    totalTurns: number
    turnTokens: Record<string, number>
    turnIndex: Record<string, number>
    contextTokens: number | null
    contextMessages: ContextEntry[]
    restoring: boolean

    isRestoring(): boolean
    isApplying(): boolean
    usageOf(msgs: { input_tokens?: number; output_tokens?: number; cache_read_input_tokens?: number; cache_creation_input_tokens?: number }[]): TokenUsage
    refreshTotalTurns(): Promise<void>
    refreshContextTokens(): Promise<void>
    refreshBranches(): Promise<void>
    syncLiveMode(sid: string): Promise<void>
    pushLive(patch: Partial<SessionLive>): Promise<void>
    changeTrustLevel(level: number): void
    pushWorkspaceRoot(): void
    selectSession(sid: string): Promise<boolean>
    createAndSelect(sopName: string, title: string, workspaceRootArg?: string | null): Promise<void>
    newSession(): void
    setAction(messageId: string, action: MessageAction | null): Promise<void>
    bulkAction(ids: string[], action: MessageAction | null): Promise<void>
    setWindowBounds(from: number, summarize: number): Promise<void>
    fork(messageId: string): Promise<void>
    switchBranch(branchId: string | null): Promise<void>
    setRestoring(v: boolean): void
  }

  const s = reactive({
    sessionId: null as string | null,
    sessionSopName: null as string | null,
    sessionSopTitle: null as string | null,
    sopMetaTools: false,
    workspaceRoot: null as string | null,
    modeId: null as string | null,
    sessionUsage: { ...EMPTY_USAGE } as TokenUsage,
    trustLevel: DEFAULT_TRUST_LEVEL,
    loadingSession: false,
    creatingSession: false,
    activeBranchId: null as string | null,
    branches: [] as Branch[],
    branchLabels: {} as Record<string, string>,
    winFrom: 0,
    winSummarize: 0,
    totalTurns: 0,
    turnTokens: {} as Record<string, number>,
    turnIndex: {} as Record<string, number>,
    contextTokens: null as number | null,
    contextMessages: [] as ContextEntry[],
    restoring: false,
  } as S)

  s.isRestoring = function (): boolean {
    return s.restoring
  }

  /** 加载 / 恢复期间：回填不是用户操作，不许推 live。 */
  s.isApplying = function (): boolean {
    return s.restoring || s.loadingSession
  }

  /**
   * 加载会话时重算累计消耗。
   *
   * 用**求和**而不是信后端某个计数字段：用量是每条消息的属性，求和不会和明细
   * 对不上。换会话时必须重算，否则上一个会话的账会挂到新的头上。
   */
  s.usageOf = function (msgs: { input_tokens?: number; output_tokens?: number; cache_read_input_tokens?: number; cache_creation_input_tokens?: number }[]): TokenUsage {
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

  /**
   * 拉每轮轮号 + token 估算。
   *
   * `turnIndex` 是**唯一的轮号来源**：目录配色、`共 M 轮`、窗口边界全读它。
   * 前端不要再用 `filter(role === 'user')` 的下标去数轮 —— 后端 `split_turns`
   * 的轮和「user 消息」不是一回事（首条非用户输入有兜底轮）。
   */
  s.refreshTotalTurns = async function (): Promise<void> {
    if (!s.sessionId) {
      s.totalTurns = 0
      s.turnTokens = {}
      s.turnIndex = {}
      return
    }
    try {
      const turns = await fetchSessionTurns(s.sessionId)
      s.totalTurns = turns.length
      const m: Record<string, number> = {}
      const idx: Record<string, number> = {}
      for (const t of turns) {
        m[t.anchor_id] = t.tokens
        idx[t.anchor_id] = t.turn_no
      }
      s.turnTokens = m
      s.turnIndex = idx
    } catch (e) {
      console.error('Failed to fetch session turns:', e)
    }
  }

  /** 拉上下文 token 估算（受窗口 + 标记影响）。失败静默，保持旧值。 */
  s.refreshContextTokens = async function (): Promise<void> {
    if (!s.sessionId) {
      s.contextTokens = null
      return
    }
    try {
      const r = await fetchContextTokens(s.sessionId)
      s.contextTokens = r.total
    } catch (e) {
      console.error('Failed to fetch context tokens:', e)
    }
  }

  /** 拉分支列表 + 给每分支算标签（稳定序号，不依赖分叉点消息还在不在）。 */
  s.refreshBranches = async function (): Promise<void> {
    if (!s.sessionId) {
      s.branches = []
      s.branchLabels = {}
      return
    }
    try {
      const r = await listBranches(s.sessionId)
      s.branches = r.branches
      const labels: Record<string, string> = {}
      r.branches.forEach((b, i) => { labels[b.id] = `分支 ${i + 1}` })
      s.branchLabels = labels
    } catch (e) {
      console.error('Failed to list branches:', e)
    }
  }

  /**
   * 把后端此刻的会话模式同步到本地 —— 流程里的「切模式」节点改的就是它。
   * 同步失败只是显示旧值，不影响对话。
   */
  s.syncLiveMode = async function (sid: string): Promise<void> {
    try {
      const res = await fetch(`/api/sessions/${sid}`)
      if (!res.ok) return
      const detail = await res.json()
      s.modeId = detail.live?.mode_id ?? null
    } catch (e) {
      console.warn('同步工作模式失败:', e)
    }
  }

  /**
   * 把 live 开关推给后端。失败只提示，不回滚本地值 —— 下次改动会再试一次。
   *
   * 加载 / 从 URL 恢复期间的回填不是用户操作，推回去纯属自己打自己。
   */
  s.pushLive = async function (patch: Partial<SessionLive>): Promise<void> {
    if (!s.sessionId || s.isApplying()) return
    try {
      await setSessionLive(s.sessionId, patch)
    } catch (e) {
      console.warn('会话实时开关同步失败', e)
    }
  }

  /** 换档位。只影响**下一轮**（本轮上限在开流时定死了），顺手落库。 */
  s.changeTrustLevel = function (level: number): void {
    s.trustLevel = level
    if (s.sessionId) {
      setTrustLevel(s.sessionId, level).catch(e =>
        console.error('Failed to persist trust level:', e),
      )
    }
  }

  /** 工作目录改了就推。`null` 也要推（那是「清空」），所以不判空。 */
  s.pushWorkspaceRoot = function (): void {
    if (!s.sessionId || s.isApplying()) return
    setWorkspaceRoot(s.sessionId, s.workspaceRoot ?? null).catch(e =>
      console.warn('保存工作目录失败:', e),
    )
  }

  /**
   * 切到某个会话（同一个会话的重载也走这里）。
   *
   * 返回是否真的切过去了 —— `restoreFromUrl` 靠它决定要不要把失效的 id
   * 从 URL 里清掉。
   */
  s.selectSession = async function (sid: string): Promise<boolean> {
    // 同一个会话的重载（标标记 / 切分支 / 外部落消息）不该把用户拽到底部，
    // 也不该重置吸底开关 —— 换成别的会话才重新开始，直接吸底。
    const sameSession = s.sessionId === sid
    if (sameSession) deps.captureAnchor()
    s.loadingSession = true
    try {
      const detail = await fetchSession(sid)
      // 拿到数据再认账：加载失败（会话没了）就不该把它记成当前会话。
      // 未读/角标靠 active 判定，切过来即清未读。
      deps.sessions.setActive(sid)
      s.sessionId = detail.session.id
      // SOP 绑定跟着会话走。
      s.sessionSopName = detail.session.sop_name ?? null
      s.activeBranchId = detail.session.active_branch_id ?? null
      s.winFrom = detail.session.win_from
      s.winSummarize = detail.session.win_summarize
      // 实例绑定跟着会话走 —— 不重置的话，切过来会带着上一个会话的绑定显示
      deps.onPluginBindings(detail.plugin_bindings ?? {})
      // 信任度跟着会话走：不重置会带着上一个会话的档位显示，
      // 而控件又会照它去写。
      s.trustLevel = detail.trust_level ?? DEFAULT_TRUST_LEVEL
      // 实时开关存在后端内存里，刷新页面靠它恢复 —— 不回填的话，
      // 用户改完工作模式一刷新就「回去了」，而服务端其实还开着。
      // `null` 与「没覆盖」是同一个意思，不要抹平成空字符串。
      s.modeId = detail.live?.mode_id ?? null
      deps.setShowThinking(detail.live?.thinking ?? deps.showThinking())
      if (detail.live?.model_id) deps.setSelectedModelId(detail.live.model_id)
      // 工作目录同样不能抹平 null：`null` 就是「没设」，工具要因此不可用。
      s.workspaceRoot = detail.workspace_root ?? null
      // 头部标题和「元工具是否开启」都要从 SOP 本体拿：列表接口只有 title，
      // 没有 meta_tools。读失败就退回「用名字显示 / 当作没开元工具」。
      if (s.sessionSopName) {
        const name = s.sessionSopName
        getSop(name)
          .then(d => {
            // 期间用户可能又切走了，别把结果写到新会话头上。
            if (s.sessionSopName !== name) return
            s.sessionSopTitle = d.spec?.title ?? null
            s.sopMetaTools = d.spec?.meta_tools ?? false
          })
          .catch(e => console.warn('读取 SOP 详情失败:', e))
      } else {
        s.sessionSopTitle = null
        s.sopMetaTools = false
      }
      // 库里存的是**传输层行布局**（tool_result 单独成行、工具名是 API 名），
      // 不能直接当 UI 用 —— 归一后和实时流出的形状一致，审批状态也一并算好。
      deps.onMessages(toUiMessages(detail.messages, deps.allTools()))
      // 整份列表被换掉了，视口会跳回顶部。分两种情况收尾。
      if (sameSession) {
        deps.restoreScroll()
      } else {
        deps.scrollToBottom(true)
      }
      s.contextMessages = detail.context_messages ?? []
      // 轮数 / 轮号只有后端算得出。
      void s.refreshTotalTurns()
      // 预览不进 DB（历史里只有原始参数），逐个补取回来，异步、失败静默。
      deps.refetchPreviews()
      // 累计消耗从历史里**重新推**，不留着上一个会话的账。
      s.sessionUsage = s.usageOf(detail.messages)
      // 上下文 token 估算跟着窗口 + 标记走，切会话后重新拉。
      void s.refreshContextTokens()
      // 分支列表也要跟着会话重拉。
      void s.refreshBranches()
      return true
    } catch (e) {
      console.error('Failed to load session:', e)
      return false
    } finally {
      s.loadingSession = false
    }
  }

  /**
   * 从创建面板建会话。
   *
   * SOP 即流：`POST /api/sessions` 带 `sop_name` 之后，后端在同一事务里把
   * 会话的起点（SOP 的 `entry`）一起写好了，不需要再单独启动流程。
   */
  s.createAndSelect = async function (
    sopName: string,
    title: string,
    workspaceRootArg: string | null = null,
  ): Promise<void> {
    if (s.creatingSession) return
    s.creatingSession = true
    try {
      const session = await createSession({ sopName, title, workspaceRoot: workspaceRootArg })
      const ok = await s.selectSession(session.id)
      if (!ok) throw new Error('会话创建后加载失败')
    } catch (e) {
      ElMessage.error(`创建会话失败：${e instanceof Error ? e.message : String(e)}`)
    } finally {
      s.creatingSession = false
    }
  }

  /**
   * 回到「还没建会话」的状态。
   *
   * 每一项都要重置：窗口边界、轮表、分支、用量都属于**那条会话**，
   * 不重置就会带着上一条会话的画法（新会话第一轮被标成「简写止 1」，
   * 而它在库里是 0）。
   */
  s.newSession = function (): void {
    // 旧会话在后台继续跑，运行时状态留在 `chatSessions` 里，切回去还在。
    // 新会话还没 id，active 置空 —— 此后旧会话的动静才会被算成未读。
    deps.sessions.setActive(null)
    s.sessionId = null
    s.sessionSopName = null
    s.sessionSopTitle = null
    s.sopMetaTools = false
    s.trustLevel = DEFAULT_TRUST_LEVEL
    s.modeId = null
    s.workspaceRoot = null
    s.winFrom = 0
    s.winSummarize = 0
    s.totalTurns = 0
    s.turnTokens = {}
    s.turnIndex = {}
    s.contextTokens = null
    s.contextMessages = []
    s.branches = []
    s.branchLabels = {}
    s.activeBranchId = null
    s.sessionUsage = { ...EMPTY_USAGE }
  }

  /** 删掉的正好是当前会话 → 界面回到创建面板。 */

  // ── 会话级写操作：改完都要重载会话 ────────────────────────────────────────

  /** 给一条消息设标记（null = 清除）。成功后本地更新 + 重载会话。 */
  s.setAction = async function (messageId: string, action: MessageAction | null): Promise<void> {
    if (!s.sessionId) return
    try {
      await setMessageAction(messageId, action)
      // 本地立即反映（列表不等往返）：然后重载会话，让后端重算上下文视图 ——
      // 否则「只看未排除」下标记完，列表不会立即跟着变。
      deps.markAction(messageId, action)
      await s.selectSession(s.sessionId)
    } catch (e) {
      console.error('Failed to set message action:', e)
    }
  }

  /** 批量给拖选出来的轮锚点设标记（null = 清除）。 */
  s.bulkAction = async function (ids: string[], action: MessageAction | null): Promise<void> {
    if (!s.sessionId || !ids.length) return
    try {
      await setMessageActions(ids, action)
      await s.selectSession(s.sessionId)
    } catch (e) {
      console.error('Failed to set message actions:', e)
    }
  }

  /** 设窗口两个轮次边界。改完重载会话：`in_context` 要按新窗口重算。 */
  s.setWindowBounds = async function (from: number, summarize: number): Promise<void> {
    if (!s.sessionId) return
    try {
      await setWindows(s.sessionId, from, summarize)
      await s.selectSession(s.sessionId)
    } catch (e) {
      console.error('Failed to set windows:', e)
    }
  }

  /** 从一条消息分叉出新分支并切过去。 */
  s.fork = async function (messageId: string): Promise<void> {
    if (!s.sessionId) return
    try {
      await createBranch(s.sessionId, messageId)
      await s.selectSession(s.sessionId)
    } catch (e) {
      console.error('Failed to fork:', e)
    }
  }

  /** 切换当前分支。 */
  s.switchBranch = async function (branchId: string | null): Promise<void> {
    if (!s.sessionId) return
    try {
      await setActiveBranch(s.sessionId, branchId)
      await s.selectSession(s.sessionId)
    } catch (e) {
      console.error('Failed to switch branch:', e)
    }
  }

  // live 开关改了立刻推 —— 下一次 LLM call / 工具调用就生效。
  watch(
    () => deps.showThinking(),
    v => { void s.pushLive({ thinking: v }) },
  )
  watch(
    () => deps.selectedModelId(),
    v => { if (v) void s.pushLive({ model_id: v }) },
  )
  watch(() => s.workspaceRoot, () => s.pushWorkspaceRoot())
  // 工作模式只能由流程推（用户切换走 `onModePick` 自己推），所以这里不挂 watch。

  /** 标记「正在恢复」，恢复期间不往 URL 回写、不推 live。 */
  s.setRestoring = function (v: boolean): void {
    s.restoring = v
  }

  return s
}
