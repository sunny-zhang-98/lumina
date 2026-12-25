<script setup lang="ts">
import {computed, onBeforeUnmount, onMounted, ref, watch} from 'vue'
import {useRoute, useRouter} from 'vue-router'
import {
  type ContextEntry,
  fetchProviders,
  fetchTools,
  fetchTrustLevels,
  fetchUsableSops,
  type Message,
  type Provider,
  type SopItem,
  type ToolDef,
  type TrustSpec,
} from '@/api/chat'
import { useFlowEditor } from '@/composables/useFlowEditor'
import { useWorkModes } from '@/composables/useWorkModes'
import { useChatSession } from '@/composables/useChatSession'
import { usePlugins } from '@/composables/usePlugins'
import { useToolApproval } from '@/composables/useToolApproval'
import { provideChatCore } from '@/composables/useChatCore'
import FlowDialog from '@/components/flow/FlowDialog.vue'
import WorkModeEditorDialog from '@/components/WorkModeEditorDialog.vue'
import {AgentSocket} from '@/api/socket/connection'
import {agentEvents} from '@/api/socket/agentEvents'
import {bus} from '@/api/bus'
import {ChatSessions} from '@/api/chatSessions'
import {runStateToMessages} from '@/api/runStateToMessage'
import { useCommands, cmd } from '@/composables/useCommands'
import RoleSettingsDialog from '@/components/RoleSettingsDialog.vue'
import SessionDialog from '@/components/SessionDialog.vue'
import CreateSessionPanel from '@/components/CreateSessionPanel.vue'
import PluginModal from '@/components/PluginModal.vue'
import MessageNav from '@/components/MessageNav.vue'
import MessageItem from '@/components/MessageItem.vue'
import BranchSwitcher from '@/components/BranchSwitcher.vue'
import ContextDigestItem from '@/components/ContextDigestItem.vue'
import WorkspacePicker from '@/components/WorkspacePicker.vue'
import UsageMeter from '@/components/UsageMeter.vue'
import ToolPreviewModal from '@/components/ToolPreviewModal.vue'
import ControlPanel from '@/components/input/ControlPanel.vue'
import {useChatScroll} from '@/composables/useChatScroll'
import {provideControlBar, type ControlBarContext} from '@/composables/useChatUi'
import {playSound, preloadSounds, setSoundEnabled, soundEnabled, unmuteSound} from '@/utils/sound'
import {ElMessage} from 'element-plus'

// ── Shared state ────────────────────────────────────────────────────────────

const messages = ref<Message[]>([])
/**
 * 当前会话是不是正在跑。
 *
 * 从 `chatSessions` 推导，不是自己维护的布尔值 —— 多会话并行时，A 在跑不代表 B
 * 在跑。以前是一个全局 ref，切到 B 会显示成「B 也在生成」，而且停止按钮会去
 * 中止 B。
 */
const isStreaming = computed<boolean>(() => {
  if (!s.sessionId) return false
  const phase = chatSessions.get(s.sessionId).run.phase
  return phase === 'streaming' || phase === 'awaiting_approval'
})
const showThinking = ref(false)
const messagesContainer = ref<HTMLElement | null>(null)

/** 输入区组件引用：清空、审批后补流、消息卡片上的「继续」。 */
const inputArea = ref<{
  clear: () => void
  resume: () => void
  stop: () => void
  continueTurn: () => void
} | null>(null)

/** 当前会话的 WS 订阅退订函数。切会话时先退旧的，避免两条订阅同时活着。 */
// ── 实时事件：一条 WS 连接，多会话共用 ──────────────────────────────────────
//
// 以前是「开 EventSource 就开流」：刷新会另起一个 loop，两个客户端看同一会话
// 会各跑一个 loop。现在 loop 归后端 `RunManager` 管，WS 连上就自动收所有会话的
// 事件，这里不再有订阅这回事。
const agentSocket = new AgentSocket()
const chatSessions = new ChatSessions()

/**
 * 正在跑的这一轮投影出来的 assistant 消息，挂在 `messages` 尾部。
 *
 * 是一组而不是一条：一轮里工具往返几次就有几条，前面的不能被清掉。
 */
const streamingMessages = computed<Message[]>(() => {
  if (!s.sessionId) return []
  const run = chatSessions.get(s.sessionId).run
  return runStateToMessages(run)
})

/** `messages` + 正在生成的那些。模板里渲染这个，不再直接渲染 `messages`。 */
const visibleMessages = computed<Message[]>(() => {
  const live = streamingMessages.value
  if (live.length === 0) return messages.value
  // 重连重放时可能已经在 `messages` 里了，别画两条
  const fresh = live.filter(m => !messages.value.some(x => x.id === m.id))
  if (fresh.length === 0) return messages.value
  return [...messages.value, ...fresh]
})

/**
 * 「run 没起来」的错误。与 WS 的 `run.phase === 'error'` 是两回事 ——
 * 那种是「run 跑了但中途失败」，这种是「请求被后端拒了、压根没起 run」，
 * 后者永远不会有 WS 事件，只能靠这条路径显示。
 */
const localRunError = ref<string | null>(null)

/**
 * 本轮以错误收场时的提示文本。
 *
 * 先看本地那条：它是更具体的原因（后端 HTTP 状态与文案原样透传），
 * 比泛泛的 WS 错误有用。
 */
const runError = computed<string | null>(() => {
  if (localRunError.value) return localRunError.value
  if (!s.sessionId) return null
  const run = chatSessions.get(s.sessionId).run
  // 直接看 `error` 有没有值，不依赖 `phase` —— `done` 等后续事件都可能改 phase
  return run.error
})

/**
 * 本轮错误里需要引导用户去修的那类（目前只有 key / 模型配置要去设置页）。
 * 其余错误只显示文案，不给「修」的入口 —— 它们不是用户在这个页面能解决的。
 */
const errorAction = computed<{ label: string; to: string } | null>(() => {
  if (localRunError.value) return null
  const code = s.sessionId ? chatSessions.get(s.sessionId).run.errorCode : null
  if (code === 'api_key') return { label: '去配置 API Key', to: '/settings/providers' }
  if (code === 'model_config') return { label: '检查模型设置', to: '/settings/providers' }
  return null
})

agentEvents({
  socket: agentSocket,
  sessions: chatSessions,
  onRunEnd(sid) {
    // 一轮结束 → 解除审批铃声的封锁，下一轮的 alert 照常响
    unmuteSound('alert')
    // 只在「本标签页正在看的那个会话」响。多开标签页时每个页面都收得到同一条
    // WS 事件，不过滤就会一片齐鸣 —— 而用户只关心眼前这一个。
    if (sid === s.sessionId) {
      // 报错也走这里（`done` / `error` 都算结束）。出错时**不**响「完成音」：
      // 那一下等于告诉用户「好了」，而实际什么都没拿到。
      if (!chatSessions.get(sid).run.error) playSound('done')
    }
    // 结束后重新读库：落库的是真相，本地攒的那份只是过程。
    // 注意顺序 —— 先 reload 再 clearRun，否则界面会先闪一下空白再填上。
    if (sid === s.sessionId) void s.selectSession(sid)
    // 出错时**不能 clearRun**：`run.error` 就是界面上那条错误提示 (`runError`)
    // 的唯一来源。清掉等于刚显示就被抹掉，用户什么都看不到。错误状态留到下一轮
    // 开始（新一轮的 `message_start` 会把 state 重置成 IDLE）。
    // 判 `error` 不判 `phase`：`error` 之后紧跟着的 `done` 事件也已经无条件
    // 保留了 error（见 sessionReducer 的 done 分支）。
    if (chatSessions.get(sid).run.error) return
    chatSessions.clearRun(sid)
  },
  onAttention(sid) {
    // 同 `onRunEnd`：本标签页没在看这个会话就不响，否则所有页面一起响。
    if (sid !== s.sessionId) return
    // 有工具等着点头才响。别的情况（别的会话跑完 / 出错）音效已经由
    // `onRunEnd` 覆盖，再响一次就是两下杂音叠在一起。
    if (chatSessions.get(sid).run.pendingApprovals.length > 0) playSound('alert')
  },
  /**
   * 刷新过页面：`run` 是空的，`tool_result` 在 `run.blocks` 里找不到属主，
   * 而界面画的卡片来自 `messages`（读库来的）—— reducer 碰不到它。
   *
   * 这里直接把那张卡翻面。结果本身已经落库，缺的只是「卡片该更新」这个动作。
   */
  onOrphanToolResult(sid, toolUseId, isError) {
    if (sid !== s.sessionId) return
    for (const m of messages.value) {
      for (const b of m.content) {
        if (b.type === 'tool_use' && b.id === toolUseId) {
          b.approvalStatus = isError ? 'denied' : 'approved'
        }
      }
    }
  },
})

// 连一次，整页共用。`connect()` 内部是幂等的，重连也由它自己管，
// 所以放在模块级调用一次就够。
agentSocket.connect()

// 提示音文件先拉一遍，第一次响才不会延迟
preloadSounds()

// ── WS 帧 → 总线的唯一转换点 ────────────────────────────────────────────────
//
// 所有连接级帧在这里**原样转发**到 `bus`，谁也不在这里写业务逻辑。
// 为什么：以前每个事件都要在这里抄一遍 `if (frame.type !== 'xxx') return`，
// 四段一模一样的代码，再加事件就得再抄一遍，清理也全靠自觉。
// 现在这一处只管投递，谁关心谁 `bus.on`，卸载时自己退订。
//
// `event` / `pong` / `error` 不走总线：
// - `event` 归 `agentEvents` 按会话归约，顺序（`seq`）必须严格，进总线会乱序；
// - `pong` 是连接层心跳，`error` 是连接内错误，都在 `connection.ts` 里处理。
agentSocket.onFrame((frame) => {
  switch (frame.type) {
    case 'plugin_status':
      bus.emit('plugin_status', frame.event)
      break
    case 'user_message':
      bus.emit('user_message', { session_id: frame.session_id, message: frame.message })
      break
    case 'flow_state':
      bus.emit('flow_state', { session_id: frame.session_id, state: frame.state })
      break
    case 'sop_changed':
      bus.emit('sop_changed', frame.notice)
      break
    default:
      break
  }
})

// 后端以 user 身份落了新消息（典型是流程发的指令）→ 重拉会话。
// 自己打字发消息时前端已乐观插入，这里按「当前会话 + 非流式」才拉，
// 避免和正在跑的一轮抢消息列表。归一走 toUiMessages，不另写一份解析。
function onUserMessage(f: { session_id: string; message: unknown }): void {
  if (f.session_id !== s.sessionId) return
  if (isStreaming.value) return
  void s.selectSession(s.sessionId)
}
bus.on('user_message', onUserMessage)

// 插件上下线是连接级推送 → 重拉工具表。
//
// `allTools` 只在这两处更新：挂载时、以及插件面板打开时。插件一断线，后端就把
// 它的工具从注册表摘掉，可前端手里的 `allTools` 还是旧的 —— 「当前模式有工具
// 离线」的提示因此永远不会亮。这里把它接到推送上来。
function onPluginStatus(): void {
  void refreshTools()
}
bus.on('plugin_status', onPluginStatus)

// `sop_changed` 不在这里订阅：它只跟 SOP 编辑器有关，由 `useSopDraft` 自己
// 按作用域订阅 / 退订。这里多接一手只会让聊天页白白依赖 SOP 的逻辑。

// ── 滚动位置（吸底 / 锚点）───────────────────────────────────────────────────
// 逻辑全在 composable 里：吸底与锚点互斥那条规则也在那儿解释。
const scroll = useChatScroll(messagesContainer)

const allTools = ref<ToolDef[]>([])

/**
 * 可选 SOP 列表，只给创建面板用。
 *
 * 只收 `ok === true` 的 —— 加载失败的 SOP 选中了也建不出来。
 */
const sops = ref<SopItem[]>([])

const providers = ref<Provider[]>([])
const selectedModelId = ref<string>('')

const trustLevels = ref<TrustSpec[]>([])

const showPluginModal = ref(false)

/**
 * 会话列表弹窗（快捷键 `s`）。
 *
 * 原先它是常驻的左侧栏，小屏下那 280px 要吃掉大半个横向空间 —— 而切会话
 * 不是每分钟都在做的事，值不当。
 */
const showSessions = ref(false)

// ── 上下文窗口 / 分支 / 轮表 / 用量：全部归 `useChatSession` ────────────────
// 它们共享一条生命周期 —— 换会话就整份替换。那些 ref 与加载逻辑在
// `composables/useChatSession.ts` 里，这里只接回来用。

/** 只显示会进上下文的消息（主列表 + 右侧目录都过滤）。初值从 URL 的 `?view=context` 读。 */
const onlyInContext = ref(useRoute().query.view === 'context')

/** 一条列表项：要么是原消息，要么是上下文里的合成条目（简写）。 */
type DisplayItem = { key: string; msg?: Message; entry?: ContextEntry }

/**
 * 主列表要渲染的条目。
 *
 * 默认就是原消息；开了「只看未排除」改用后端给的**上下文视图** —— 简写
 * 的轮在这里是一条合成文本，而不是原消息（若只按「消息在不在上下文里」过滤，
 * 简写轮的助手消息会全部消失，只剩用户消息）。
 */
const displayItems = computed<DisplayItem[]>(() => {
  if (!onlyInContext.value) {
    // 用 `visibleMessages` 而不是 `messages`：正在生成的那条还没落库，
    // 它只存在于 `RunState` 里，投影成 Message 后挂在尾部
    return visibleMessages.value.map(m => ({ key: m.id, msg: m }))
  }
  const byId = new Map(messages.value.map(m => [m.id, m]))
  const items: DisplayItem[] = []
  for (const e of s.contextMessages) {
    if (e.kind === 'original') {
      const m = byId.get(e.id)
      if (m) items.push({ key: m.id, msg: m })
    } else {
      items.push({ key: `${e.id}:${e.kind}`, entry: e })
    }
  }
  // 流式消息还没落库，`s.contextMessages` 里没有它，单独补到末尾
  for (const m of streamingMessages.value) items.push({ key: m.id, msg: m })
  return items
})


const s = useChatSession({
  sessions: chatSessions,
  allTools: () => allTools.value,
  showThinking: () => showThinking.value,
  setShowThinking: v => { showThinking.value = v },
  selectedModelId: () => selectedModelId.value,
  setSelectedModelId: v => { selectedModelId.value = v },
  onMessages: msgs => { messages.value = msgs },
  onPluginBindings: b => { pluginsCtl.sessionBindings = b },
  markAction: (messageId, action) => {
    const m = messages.value.find(x => x.id === messageId)
    if (m) m.action = action
  },
  captureAnchor: scroll.captureAnchor,
  restoreScroll: scroll.restoreScroll,
  scrollToBottom: scroll.scrollToBottom,
  refetchPreviews: () => refetchPreviews(),
})

// ── 工具审批：预览块 / 待审批定位 / 批准与拒绝 ──────────────────────────────
const {
  previewBlock,
  previewModalRef,
  refetchPreviews,
  openPreview,
  closePreview,
  firstPending,
  handleApprove,
  denyTool,
} = useToolApproval({
  sessionId: () => s.sessionId,
  messages: () => messages.value,
  visibleMessages: () => visibleMessages.value,
  sessions: chatSessions,
  resume: () => inputArea.value?.resume(),
})
/**
 * 流式内容变化时保持吸底。
 *
 * `scrollToBottom(true)` 只在「发消息 / 切会话」时被调用过，而回复是**一点点
 * 长出来**的：那些增长不会触发任何滚动，于是吸底看起来失效了。
 *
 * 这里盯 `displayItems`：新消息进来、流式文本变长都会让它重算。不传 `force`，
 * 吸底关着（用户正在翻历史）就什么都不做 —— 那条互斥规则留在 composable 里。
 */
watch(
  () => displayItems.value.length,
  () => scroll.scrollToBottom(),
)
// 流式那条的高度是在同一条消息里长出来的，长度不变但内容变了，得单独盯一次
watch(
  () => streamingMessages.value.map(m => m.content.length).join(','),
  () => scroll.scrollToBottom()
)
// `s.sessionId` 等会话状态由 `useChatSession` 提供（见下方），这里不再自己声明。

// ── Plugins ─────────────────────────────────────────────────────────────────
// 状态（插件列表 / 加载中 / 本会话绑定）与拉取逻辑在 `usePlugins` 里 ——
// 见 `composables/usePlugins.ts`。写请求由 `PluginModal` 自己发（它才拿得到
// 失败详情），成功后 emit 回来覆盖这里的副本 —— 面板上显示的东西始终是
// 「服务端说的事实」。
const pluginsCtl = usePlugins({
  sessionId: () => s.sessionId,
  isOpen: () => showPluginModal.value,
})

// ── Composable ──────────────────────────────────────────────────────────────

// ── Data loading ────────────────────────────────────────────────────────────

async function loadToolsAndProviders(): Promise<void> {
  // 两份数据各拉各的，**不要**放进同一个 `Promise.all`：
  // 任何一个失败都会让 `allTools` / `providers` 一起空掉，而它们空掉的后果
  // 不是「少个下拉」，是「所有工具都被判成离线」「模型选不了」——错得离谱
  // 又离原因很远。
  const [tools, provs] = await Promise.all([
    fetchTools().catch(e => {
      console.error('Failed to load tools:', e)
      return allTools.value
    }),
    fetchProviders().catch(e => {
      console.error('Failed to load providers:', e)
      return providers.value
    }),
  ])
  allTools.value = tools
  providers.value = provs
  // 设置默认模型
  const firstModel = provs[0]?.models[0]
  if (firstModel && !selectedModelId.value) selectedModelId.value = firstModel.id

  await loadTrustLevels()
  // SOP 单独拉：它挂了只影响「能不能建会话」，不该把角色和工具一起拖下水。
  await refreshSops()
  // 插件列表单独拉：它挂了不该把角色和工具一起拖下水（角色面板要用它列可选状态）
  await pluginsCtl.refreshPlugins()
}

/** 重取可用 SOP 列表。失败保留旧值，不让创建面板突然变空。 */
async function refreshSops(): Promise<void> {
  try {
    sops.value = await fetchUsableSops()
  } catch (e) {
    console.error('Failed to refresh SOPs:', e)
  }
}

/**
 * 拉档位表。失败时保留空表 —— 控件会渲染不出来，但对话本身不受影响，
 * 后端仍会用默认档。不为了一个展示用的表把整页拖挂。
 */
async function loadTrustLevels(): Promise<void> {
  try {
    const { default_level, levels } = await fetchTrustLevels()
    trustLevels.value = levels
    s.trustLevel = default_level
  } catch (e) {
    console.error('Failed to fetch trust levels:', e)
  }
}

/**
 * 重取工具表。
 *
 * 工具不是静态的：插件在页面加载之后连上来才会把工具注册进后端 registry，
 * 而 `allTools` 只在挂载时拉过一次。角色面板的选择弹窗打开时调这个，
 * 否则插件工具永远进不了候选（要刷新整个页面才看得到）。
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

// ── URL 同步 ────────────────────────────────────────────────────────────────
//
// 「现在在哪」写进 query，刷新能原样回来。会话 id 决定看哪段历史 —
// 角色体系已由 SOP 取代，这里不再有「当前角色」这个轴。

const route = useRoute()
const router = useRouter()

/** URL 里的单值 query。重复参数 / 缺省一律当没有 —— 不当数组解。 */
function queryValue(name: string): string {
  const v = route.query[name]
  return typeof v === 'string' ? v : ''
}

function syncUrl(): void {
  if (s.isRestoring()) return

  const next: Record<string, string> = {}
  if (s.sessionId) next.session = s.sessionId
  if (onlyInContext.value) next.view = 'context'

  // 没变就别动 history。否则每个 watch 触发都是一次真实的导航。
  const same = Object.entries(next).every(([k, v]) => queryValue(k) === v)
    && Object.keys(route.query).every(k => k in next)
  if (same) return
  // replace 而非 push：换会话不该在后退历史里堆一长串，后退键应当离开本页，
  // 而不是在参数之间来回跳。
  router.replace({ query: next }).catch(e => console.error('Failed to sync URL:', e))
}

/** 切「渲染视图 / 全部」：状态走 URL，刷新不丢。 */
function setOnlyInContext(v: boolean): void {
  onlyInContext.value = v
  syncUrl()
}

/**
 * 从 URL 恢复。会话绑定的 SOP 由会话自己决定（`session.sop_name`），
 * URL 里不再记角色 —— 那套 id 已经不存在了。
 */
async function restoreFromUrl(): Promise<void> {
  s.setRestoring(true)
  try {
    const sid = queryValue('session')
    if (sid && !(await s.selectSession(sid))) {
      // 会话被删了 / id 是脏的：留在 URL 里会每次刷新都白失败一次
      s.sessionId = null
    }
  } finally {
    // 收尾这一次是**权威的**：无论上面成功与否，都把 URL 对齐到真实状态
    s.setRestoring(false)
    syncUrl()
  }
}

onMounted(async () => {
  await loadToolsAndProviders()
  // `loadWorkModes` 不在这里调 —— 此刻 `s.sessionSopName` 还是 null（要等
  // `restoreFromUrl` 把会话读出来才知道绑了哪份 SOP），调了必然空转。
  // 它由下面那个 watch 驱动。
  await restoreFromUrl()
})

// ── 会话级实时开关：改完立刻 PATCH，后端下一次 LLM call / 工具调用就生效 ──
//
// **没有「问答模式」了**：全局禁工具的开关已废。要限制工具，用工作模式 ——
// 那是可编辑的放行策略，比一个布尔开关精确得多。
//
// **也没有 `role_id`**：角色即流，进了会话就定死了，能切的只有工作模式。
//
// 模式表 / 当前模式 / 模式编辑弹窗都在 `useWorkModes` 里（见
// `composables/useWorkModes.ts`）；这里只是接线。

// 之后再 watch。`useWorkModes` 内部的 watch 用的是 getter，此刻取值才有效。
const modes = useWorkModes({
  sessionSopName: () => s.sessionSopName,
  modeId: () => s.modeId,
  allTools: () => allTools.value,
})

// 会话 id 变了就同步 URL —— 同上，必须在解构出 `s.sessionId` 之后再 watch。
watch(() => s.sessionId, syncUrl)

// 上下文估算要跟着对话走：每轮结束（含出错 / 撞上限 / 手动停止）都重拉一次，
// 否则头部那颗 chip 会停在发消息之前的值。所有结束态都会把 `isStreaming`
// 置回 false，所以盯这一个信号就够，不必在每个 onDone/onError 里各接一次。
//
// 轮表也要一起重拉：`s.turnIndex` 只在 `/turns` 回来后才填，而这一轮锚点
// （用户发出的那条）在流式**开始**时就已在 `messages` 里了 —— 不重拉的话
// 目录里这一轮要等到下一次切会话才冒出来。
watch(isStreaming, streaming => {
  if (!streaming) {
    void s.refreshContextTokens()
    void s.refreshTotalTurns()
  }
})

/** 顶部「角色设置」：打开角色编辑弹窗。 */
function openRoleEditor(): void {
  roleEditorsRef.value?.openRoleEditor()
}

/** 创建会话面板上的「＋ 新建 SOP」：复用同一个 create 模式弹窗。 */
function openCreateRole(): void {
  roleEditorsRef.value?.openCreateRole()
}

/** 卡片上的「编辑」：打开同一份弹窗，先指向要编的那份 SOP。 */
function openEditSop(sopName: string): void {
  roleEditorsRef.value?.openEditSop(sopName)
}

/** 角色设置弹窗（开合与编谁都在组件内部，这里只调它的三个入口）。 */
const roleEditorsRef = ref<{
  openRoleEditor: () => void
  openCreateRole: () => void
  openEditSop: (sopName: string) => void
  anyOpen: () => boolean
} | null>(null)

/** 新建会话：清掉当前会话相关的一切，回到创建面板。 */
function handleNewSession(): void {
  s.newSession()
  messages.value = []
  inputArea.value?.clear()
  // 还没落库的会话没有绑定
  pluginsCtl.sessionBindings = {}
}

/** 删掉的正好是当前会话 → 界面回到创建面板。 */
function handleSessionDeleted(sid: string): void {
  if (sid === s.sessionId) handleNewSession()
}



// ── Helpers ─────────────────────────────────────────────────────────────────

/**
 * ── 流程 ──
 *
 * 弹窗、运行态卡片全在 composable 里；这里只接线。
 */
const flow = useFlowEditor({
  sessionId: () => s.sessionId,
  syncLiveMode: sid => { void s.syncLiveMode(sid) },
})

/**
 * 全局快捷键。接线都在这里，判定规则在 `useCommands` 里。
 *
 * 裸字母（`y` / `n` / `t` / `c` / `i`）只在**不在输入框里打字**时生效，这是
 * 注册表的既定规则（`allowInInput` 不声明就不抢输入）。
 */
const { register: registerCommands, holdScope, available: availableCommands } = useCommands()

registerCommands(
  cmd('chat.approve', ['y'], 'chat', '批准这次工具调用')(
    () => firstPending.value !== null,
    () => {
      const pending = firstPending.value
      if (pending) handleApprove(pending.toolId, pending.messageId)
    },
  ),
  cmd('chat.deny', ['n'], 'chat', '拒绝这次工具调用')(
    () => firstPending.value !== null,
    () => {
      const pending = firstPending.value
      if (pending) denyTool(pending.messageId, pending.toolId)
    },
  ),
  cmd('chat.sessions', ['s'], 'chat', '会话列表')(() => true, () => {
    showSessions.value = true
  }),
  {
    // 弹窗里的输入框（拒绝理由、面板搜索框）也要能 Esc 关掉
    ...cmd('modal.escape', ['Escape'], 'modal', '关闭弹窗')(() => true, () => {
      /*
       * 谁开着就关谁，从深到浅：预览 → 会话列表。
       *
       * 全屏预览内部还有「理由输入」这一层，Esc 要先退那一层再退弹窗 —— 层级
       * 判定留在组件里，这里只转发。注册表管「谁收到」，组件管「收到之后退哪一层」。
       */
      if (previewBlock.value) {
        previewModalRef.value?.onKeydown(new KeyboardEvent('keydown', { key: 'Escape' }))
      } else if (showSessions.value) {
        // el-dialog 自己也认 Esc，但只在焦点在弹窗内时才生效 ——
        // 焦点还留在输入框的话，只有这里关得掉它
        showSessions.value = false
      }
    }),
    allowInInput: true,
  },
)

/**
 * 所有浮层都占 `modal` 作用域，交给 useModal 统一管：开占关放，
 * 顺带注册 Esc 关闭。会话 / 插件弹窗原先没有任何按键约定，于是开着时
 * 按 `y` 会批准背后那张看不见的审批卡 —— 作用域解决的正是这类问题。
 */
/**
 * 插件弹窗 / 角色抽屉 / 会话列表弹窗开着时要占 `modal` 作用域：否则开着的时候
 * 按 `y` 会批准背后那张看不见的审批卡。Esc 仍由上面的 `modal.escape` 统一处理。
 *
 * `el-dialog` 自己走 useModal，但那是它内部的一套，不会替 `useCommands`
 * 的注册表让出 `modal` —— 两套作用域各管各的，所以这里必须自己占。
 */
// 角色弹窗自己的开合在 RoleSettingsDialog 里，这里问它一下；插件/会话弹窗状态在本文件。
const hasRoleDialogOpen = (): boolean => roleEditorsRef.value?.anyOpen() ?? false

let releaseModalScope: (() => void) | null = null
watch(
  () => !!(hasRoleDialogOpen() || showPluginModal.value || showSessions.value),
  open => {
    if (open && !releaseModalScope) releaseModalScope = holdScope('modal')
    else if (!open && releaseModalScope) {
      releaseModalScope()
      releaseModalScope = null
    }
  },
)

onBeforeUnmount(() => {
  // 总线订阅要退 —— 否则组件销毁后事件还会投给已失效的闭包。
  // `flow_state` 的订阅在 useFlowEditor 里（单例，随页面存活）。
  bus.off('user_message', onUserMessage)
  bus.off('plugin_status', onPluginStatus)
  agentSocket.close()
})

// ── 控件栏上下文（`ControlBar` 注入）─────────────────────────────────────
//
// 这些是「会话级 UI 配置」，不是输入区自己的状态 —— 从 ControlPanel 一路当 props
// 传下去只会让中间层变成转发箱。组装成一个对象 provide 给 ControlBar。
provideControlBar(
  computed<ControlBarContext>(() => ({
    showThinking: showThinking.value,
    soundEnabled: soundEnabled.value,
    workModes: modes.workModes,
    currentMode: modes.currentMode,
    modeId: s.modeId,
    currentModeId: modes.currentModeId,
    sopMetaTools: s.sopMetaTools,
    offlineModeTools: modes.offlineModeTools,
    trustLevels: trustLevels.value,
    trustLevel: s.trustLevel,
    providers: providers.value,
    selectedModelId: selectedModelId.value,
    isStreaming: isStreaming.value,
    sessionId: s.sessionId,

    setShowThinking: v => { showThinking.value = v },
    toggleSound: () => { setSoundEnabled(!soundEnabled.value) },
    editMode: id => modes.openModeEditor(id),
    changeTrust: level => s.changeTrustLevel(level),
    selectModel: id => { selectedModelId.value = id },
  })),
)

// ── 输入区上下文：状态归 ChatView，动作归 ControlPanel ────────────────────────
//
// 输入区不在本组件里（`ControlPanel.vue`），但 `s.sessionId` / `messages` / `isStreaming`
// 这些是「整页共享」的 —— WS 归约、会话加载、流程推进都在写它们，所以留在
// ChatView 持有，输入区通过 setter 回写。发送这一整套动作（发消息 / 继续 /
// 补流 / 中断）则归输入区，因为触发点在那儿。
provideChatCore({
  get sessionId() { return s.sessionId },
  setSessionId: v => { s.sessionId = v },
  get sessionSopName() { return s.sessionSopName },
  get messages() { return messages.value },
  pushMessage: m => { messages.value.push(m) },
  get isStreaming() { return isStreaming.value },
  sessions: chatSessions,
  get sessionBindings() { return pluginsCtl.sessionBindings },
  get trustLevel() { return s.trustLevel },
  setTrustLevel: v => { s.trustLevel = v },
  get trustLevels() { return trustLevels.value },
  get showThinking() { return showThinking.value },
  setShowThinking: v => { showThinking.value = v },
  get selectedModelId() { return selectedModelId.value },
  setSelectedModelId: v => { selectedModelId.value = v },
  get localRunError() { return localRunError.value },
  setLocalRunError: v => { localRunError.value = v },
  scrollToBottom: force => scroll.scrollToBottom(force),
  onFlowChanged: sid => { void flow.refreshFlowState(sid); void s.syncLiveMode(sid) },
  submitFlowInput: text => flow.submitInput(text, s.sessionId),
})
</script>

<template>
  <div class="app-layout">
    <!-- ═══ CENTER ═══ -->
    <!--
      还没建会话：满屏的创建面板。SOP 即流 ��— 在这里选定，进了会话就定了。
      注意传的是 `sops` 而不是 `roles`：建会话认 `sop_name`，不认角色 id。
    -->
    <CreateSessionPanel
      v-if="!s.sessionId"
      :sops="sops"
      :creating="s.creatingSession"
      @create="s.createAndSelect"
      @createSop="openCreateRole"
      @editSop="openEditSop"
      @openSessions="showSessions = true"
      @deleted="refreshSops"
    />

    <main v-else class="chat-view">
      <div class="chat-header">
        <h1><Icon name="agent" :size="18" /> {{ s.sessionSopTitle || s.sessionSopName || '未绑定 SOP' }}</h1>

        <!-- 角色 = 流：提示词就是这张流的「人设」，放在顶部随手可改 -->
        <button class="hdr-link" title="编辑当前角色的提示词与工具" @click="openRoleEditor">角色配置</button>

        <!-- 会话列表入口：没有按钮的话用户只能靠快捷键 `s` 摸到它 -->
        <button class="hdr-link" title="切换会话（快捷键 s）" @click="showSessions = true">会话</button>

        <button class="hdr-link" title="查看插件与实例绑定" @click="showPluginModal = true">插件</button>

        <BranchSwitcher
          v-if="s.sessionId"
          :activeBranchId="s.activeBranchId"
          :branches="s.branches"
          :branchLabels="s.branchLabels"
          @switch="s.switchBranch"
        />

        <!-- 工作目录：本机工具的作用范围。放顶栏，和角色 / 会话这些「这一整个会话怎么跑」的在同一层 -->
        <WorkspacePicker v-model="s.workspaceRoot" :disabled="!s.sessionId" />

        <UsageMeter
          v-if="s.sessionId"
          :usage="s.sessionUsage"
          :contextTokens="s.contextTokens"
        />
      </div>

      <div class="messages-wrap">
        <!--
          消息目录：浮在消息区右侧，默认收成一条窄竖条，鼠标移入展开。
          放在 `messages-wrap` 里而不是 `.app-layout` 下 —— 它是浮动层，不该
          参与 flex 横向分配，否则小屏下会一直吃掉对话区的宽度。
        -->
        <MessageNav
          :messages="messages"
          :winFrom="s.winFrom"
          :totalTurns="s.totalTurns"
          :turnTokens="s.turnTokens"
          :turnIndex="s.turnIndex"
          :winSummarize="s.winSummarize"
          :onlyInContext="onlyInContext"
          @scrollTo="scroll.scrollToMessage"
          @setWindows="s.setWindowBounds"
          @bulkAction="s.bulkAction"
          @toggleOnlyInContext="setOnlyInContext(!onlyInContext)"
        />

        <!-- 本轮报错：错误事件在这里显形。以前只进 `run.error`，界面无一处读取。 -->
        <div v-if="runError" class="run-error">
          <span class="run-error__icon"><Icon name="warnFilled" :size="14" /></span>
          <span class="run-error__text">{{ runError }}</span>
          <el-button v-if="errorAction" link type="primary" @click="router.push(errorAction.to)">
            {{ errorAction.label }}
          </el-button>
        </div>
        <div class="messages" ref="messagesContainer" @scroll="scroll.onScroll">
        <div v-if="messages.length === 0" class="empty-hint">
          <p v-if="!s.sessionSopName">这个会话没有绑定 SOP，没有流程可走。</p>
          <p v-else>向「{{ s.sessionSopTitle || s.sessionSopName }}」发送消息</p>
        </div>

        <!--
          每条消息是一个独立组件：这样父组件（本文件）的 render 不再读
          `msg.content` 里的块属性，流式时只有**正在变的那一条**重渲，
          其余历史条目的组件树完全不参与 diff。详见 `MessageItem.vue` 顶部注释。

          `item.entry` 是上下文里的合成条目（简写），渲染成只读卡片 ——
          它不是任何人说过的话，所以不走 `MessageItem`。
        -->
        <template v-for="item in displayItems" :key="item.key">
          <ContextDigestItem v-if="item.entry" :entry="item.entry" />
          <MessageItem
            v-else-if="item.msg"
            :msg="item.msg"
            :is-streaming="isStreaming"
            :all-tools="allTools"
            :trust-levels="trustLevels"
            :sop-modes="modes.sopSpec?.modes"
            @approve="tid => handleApprove(tid, item.msg!.id)"
            @deny="(tid, reason) => denyTool(item.msg!.id, tid, reason)"
            @preview="block => openPreview(item.msg!, block)"
            @continue="() => inputArea?.continueTurn()"
            @set-action="s.setAction"
            @fork="s.fork"
          />
        </template>
      </div>
        <button
          v-if="scroll.showScrollBtn"
          class="scroll-to-bottom"
          title="回到底部"
          @click="scroll.scrollToBottom(true)"
        >↓</button>
      </div>

      <div class="input-area">
        <ControlPanel
          ref="inputArea"
          :current-step-id="flow.flowState?.current_step?.id ?? null"
          :current-step-type="flow.flowState?.current_step?.type ?? null"
          :sop-name="s.sessionSopName"
          :awaiting-input="!!flow.awaitingInput"
          :input-hint="(flow.awaitingInput?.config?.input_hint as string | undefined)"
          :providers="providers"
          :selected-model-id="selectedModelId"
          @refresh-flow="flow.refreshFlowState(s.sessionId)"
        />

        <!--
          快捷键提示。内容来自 `useCommands` 的 `available` —— 和真正参与匹配的
          是同一份判定，所以不会出现「提示说能按、按了没反应」。一个命令都没
          可用时整条不占位。
        -->
        <div v-if="availableCommands.length > 0" class="hotkey-hint">
          <span v-for="cmd in availableCommands" :key="cmd.id" class="hotkey-item">
            <kbd>{{ cmd.keys[0] }}</kbd>{{ cmd.desc }}
          </span>
        </div>
      </div>
    </main>

    <!-- ═══ 会话列表弹窗（s）═══ -->
    <SessionDialog
      v-model:visible="showSessions"
      :currentSessionId="s.sessionId"
      @select="sid => void s.selectSession(sid)"
      @create="handleNewSession"
      @deleted="handleSessionDeleted"
    />

    <!-- ═══ SOP 弹窗：顶部「角色配置」/ ＋新建 / 卡片「编辑」 ═══ -->
    <RoleSettingsDialog
      ref="roleEditorsRef"
      :sessionSopName="s.sessionSopName"
      :allTools="allTools"
      :providers="providers"
      @saved="refreshSops"
      @refreshTools="refreshTools"
    />

    <!-- ═══ Plugin Modal ═══ -->
    <PluginModal
      v-model:visible="showPluginModal"
      :sessionId="s.sessionId"
      :plugins="pluginsCtl.plugins"
      :pluginsLoading="pluginsCtl.pluginsLoading"
      :bindings="pluginsCtl.sessionBindings"
      @refresh="pluginsCtl.refreshPlugins"
      @update:bindings="pluginsCtl.sessionBindings = $event"
    />

    <!-- ═══ Context View Modal ═══ -->
    <!-- ═══ Tool Preview (全屏) ═══ -->
    <ToolPreviewModal
      v-if="previewBlock"
      ref="previewModalRef"
      :block="previewBlock.block"
      :all-tools="allTools"
      @close="closePreview"
      @approve="handleApprove(previewBlock.block.id, previewBlock.messageId)"
      @deny="denyTool(previewBlock.messageId, previewBlock.block.id, $event)"
    />

    <!--
      模式编辑：只改当前这一个模式。
      传 `sop-name` 让它自己发 `PATCH /api/sops/{name}/modes/{id}` ——
      这里没有草稿机制，不需要（也不该）知道整份 SOP 是怎么存的。
    -->
    <WorkModeEditorDialog
      v-if="modes.editingModeId && s.sessionSopName"
      v-model="modes.showModeEditor"
      :mode-id="modes.editingModeId"
      :mode="modes.editingMode"
      :sop-name="s.sessionSopName"
      :all-tools="allTools"
      :policies="modes.sopSpec?.policies ?? {}"
      @saved="modes.loadWorkModes"
    />

    <!-- ═══ 流程编排弹窗（f） ═══ -->
    <FlowDialog
      v-model="flow.showDialog"
      :sop-name="s.sessionSopName"
      :current-step-id="flow.flowState?.current_step?.id ?? null"
      :session-defaults="{
        thinking: showThinking,
        model_id: selectedModelId || null,
        trust_level: s.trustLevel,
      }"      :providers="providers"
      :all-tools="allTools"
    />
  </div>
</template>

<style scoped>
.run-error {
  display: flex;
  gap: var(--ds-r-sm);
  align-items: flex-start;
  margin: 0 0 var(--ds-r-sm);
  padding: var(--ds-r-sm) var(--ds-r-md);
  border: 1px solid var(--ds-danger);
  border-radius: var(--ds-r-md);
  background: var(--ds-danger-bg);
  color: var(--ds-danger);
  font-size: 13px;
  line-height: 1.5;
}
.run-error__text {
  /* 错误正文常含长串（模型名、请求编号），必须能折行，否则撑破布局 */
  word-break: break-word;
  white-space: pre-wrap;
}

/* ── Layout ─────────────────────────────────────────────────── */
.app-layout {
  display: flex;
  height: 100%;
  width: 100%;
  position: relative;
  z-index: 1;
}

/* ── Center: Chat ───────────────────────────────────────────── */
.chat-view {
  flex: 1;
  display: flex;
  flex-direction: column;
  min-width: 0;
  background: var(--ds-panel);
  backdrop-filter: var(--ds-glass-blur);
}

.chat-header {
  display: flex;
  align-items: center;
  gap: 12px;
  padding: 16px;
  border-bottom: 1px solid var(--ds-border);
  flex-shrink: 0;
}

.chat-header h1 {
  font-size: 1.15rem;
  margin: 0;
}

/* 顶部文字链接：无边框无底色，hover 才变淡 → 深，靠颜色变化提示可点 */
.hdr-link {
  border: none;
  background: transparent;
  padding: 2px 4px;
  font-size: 0.85rem;
  font-family: inherit;
  color: var(--ds-text-soft);
  cursor: pointer;
  white-space: nowrap;
  transition: color 0.15s;
}

.hdr-link:hover {
  color: var(--ds-text-strong);
}

/* 「新建会话」—— 主操作，用主色，和左侧紫色的辅助按钮区分 */


/* Messages */
.messages-wrap {
  position: relative;
  flex: 1;
  min-height: 0;
  display: flex;
  flex-direction: column;
  /* 消息目录（MessageNav）绝对定位的基准 */
  isolation: isolate;
}

.messages {
  flex: 1;
  overflow-y: auto;
  /* 右边留出消息目录的宽度：它浮在消息区上，不留白的话文字会被横条压住 */
  padding: 16px 76px 16px 16px;
  display: flex;
  flex-direction: column;
  gap: 16px;
}

/* 「回到底部」浮标：钉在消息区右下角，不随内容滚动 */
.scroll-to-bottom {
  position: absolute;
  right: 78px;
  bottom: 14px;
  width: 36px;
  height: 36px;
  display: flex;
  align-items: center;
  justify-content: center;
  border: 1px solid var(--ds-border-strong);
  border-radius: 50%;
  background: var(--ds-surface);
  color: var(--ds-text);
  font-size: 1.1rem;
  line-height: 1;
  cursor: pointer;
  box-shadow: var(--ds-shadow-float);
}

.scroll-to-bottom:hover {
  background: var(--ds-surface);
}

.empty-hint {
  color: var(--ds-text-soft);
  text-align: center;
  margin-top: 40px;
}

/* Input */
/* 流程条样式 → 已随模板搬进 `components/input/ControlPanel.vue` */

.input-area {
  padding: 12px 16px;
  border-top: 1px solid var(--ds-border);
  flex-shrink: 0;
  position: relative;
}

/* 控件栏：左控件组 / 右发送，`margin-left: auto` 把发送顶到最右 */
/* → 已随模板搬进 `components/input/ControlPanel.vue`（输入模式内的控件栏） */

/* 快捷键提示条：轻到不影响阅读，只在有可用命令时出现 */
.hotkey-hint {
  display: flex;
  flex-wrap: wrap;
  gap: 12px;
  margin-top: 6px;
  font-size: 0.72rem;
  color: var(--ds-text-dim);
}

.hotkey-item {
  display: inline-flex;
  align-items: center;
  gap: 4px;
  white-space: nowrap;
}

.hotkey-hint kbd {
  font-family: var(--ds-font-mono);
  font-size: 0.7rem;
  line-height: 1;
  padding: 1px 5px;
  border: 1px solid var(--ds-border-strong);
  border-bottom-width: 2px;
  border-radius: var(--ds-r-sm);
  background: var(--ds-surface-2);
  color: var(--ds-text-soft);
}

</style>
