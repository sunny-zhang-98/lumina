<script setup lang="ts">
import {computed, nextTick, onBeforeUnmount, onMounted, provide, ref, watch} from 'vue'
import {useRoute, useRouter} from 'vue-router'
import {
  abortRun,
  approveTool,
  type Branch,
  type ContextEntry,
  createBranch,
  createSession,
  EMPTY_USAGE,
  fetchContextTokens,
  fetchPlugins,
  fetchProviders,
  fetchRoles,
  fetchSession,
  fetchSessionTurns,
  fetchToolPreview,
  fetchTools,
  fetchTrustLevels,
  fetchUsableSops,
  listBranches,
  type Message,
  type MessageAction,
  type PluginInfo,
  postMessage,
  type Provider,
  type Role,
  uploadAsset,
  setActiveBranch,
  setMessageAction,
  setMessageActions,
  setTrustLevel,
  setSessionLive,
  type SessionLive,
  setWindows,
  startRun,
  type SopItem,
  type TokenUsage,
  type ToolDef,
  type ToolUseBlock,
  totalTokens,
  type TrustSpec,
} from '@/api/chat'
import { useFlowEditor } from '@/composables/useFlowEditor'
import FlowDialog from '@/components/flow/FlowDialog.vue'
import WorkModeEditorDialog from '@/components/WorkModeEditorDialog.vue'
import {plainBlock} from '@/utils/markdown'
import {toUiMessages} from '@/utils/messageShape'
import {AgentSocket} from '@/api/socket/connection'
import {agentEvents} from '@/api/socket/agentEvents'
import {bus} from '@/api/bus'
import {ChatSessions} from '@/api/chatSessions'
import {runStateToMessages} from '@/api/runStateToMessage'
import {useCommands} from '@/composables/useCommands'
import RoleSettingsDialog from '@/components/RoleSettingsDialog.vue'
import SessionPanel from '@/components/SessionPanel.vue'
import { getSop } from '@/api/flow'
import type { SopSpec, ModeDef } from '@/api/flow'
import CreateSessionPanel from '@/components/CreateSessionPanel.vue'
import PluginModal from '@/components/PluginModal.vue'
import MessageNav from '@/components/MessageNav.vue'
import MessageItem from '@/components/MessageItem.vue'
import BranchSwitcher from '@/components/BranchSwitcher.vue'
import ContextDigestItem from '@/components/ContextDigestItem.vue'
import ModelSelector from '@/components/ModelSelector.vue'
import WorkspacePicker from '@/components/WorkspacePicker.vue'
import ToolPreviewModal from '@/components/ToolPreviewModal.vue'
import InstructionPanel from '@/components/InstructionPanel.vue'
import VoiceWave from '@/components/VoiceWave.vue'
import {useInstructionMode} from '@/composables/useInstructionMode'
import {useVoiceInput} from '@/composables/useVoiceInput'
import {useChatScroll} from '@/composables/useChatScroll'
import {createInstruction} from '@/api/instructions'
import {playSound, preloadSounds, setSoundEnabled, soundEnabled, muteSound, unmuteSound} from '@/utils/sound'
import {ElMessage} from 'element-plus'
import {ElDialog} from 'element-plus'

// ── Shared state ────────────────────────────────────────────────────────────

const messages = ref<Message[]>([])
const inputText = ref('')
const sessionId = ref<string | null>(null)

/**
 * 待发送的图片。
 *
 * 选好就**立刻上传**拿到 asset_id，发送时只带 id（见 `sendMessage`）。
 * 这样发送这一下是纯 JSON，不会因为几张图而卡在 multipart 上传上；
 * 用户在等待时也能先删掉不想要的。
 */
const pendingImages = ref<Array<{
  assetId: string
  mediaType: string
  width: number
  height: number
  /** 上传中的本地预览 URL；上传完成后仍用它显示，省一次取回。 */
  previewUrl: string
}>>([])
/** 上传中：期间禁用发送，避免发出「有图但图还没传完」的消息。 */
const uploadingImages = ref(0)

/** 选定 / 粘贴 / 拖进来的文件 → 上传 → 进待发列表。 */
async function addImages(files: File[]): Promise<void> {
  const images = files.filter(f => f.type.startsWith('image/'))
  if (images.length === 0) return
  uploadingImages.value += images.length
  try {
    for (const f of images) {
      try {
        const asset = await uploadAsset(f)
        pendingImages.value.push({
          assetId: asset.asset_id,
          mediaType: asset.media_type,
          width: asset.width,
          height: asset.height,
          previewUrl: URL.createObjectURL(f),
        })
      } catch (e) {
        ElMessage.error(`图片上传失败：${e instanceof Error ? e.message : String(e)}`)
      } finally {
        uploadingImages.value -= 1
      }
    }
  } finally {
    if (uploadingImages.value < 0) uploadingImages.value = 0
  }
}

/** 从待发列表移除，并释放本地预览 URL。 */
function removePendingImage(i: number): void {
  const item = pendingImages.value[i]
  if (item) URL.revokeObjectURL(item.previewUrl)
  pendingImages.value.splice(i, 1)
}

/** 粘贴图片直接变成附件（截图后 Ctrl+V 是最常见的路径）。 */
function onPaste(e: ClipboardEvent): void {
  const files = Array.from(e.clipboardData?.files ?? [])
  if (files.some(f => f.type.startsWith('image/'))) {
    e.preventDefault()
    void addImages(files)
  }
}

/** 拖拽落进输入区。 */
function onDrop(e: DragEvent): void {
  const files = Array.from(e.dataTransfer?.files ?? [])
  if (files.some(f => f.type.startsWith('image/'))) {
    e.preventDefault()
    void addImages(files)
  }
}

/** 文件选择框。 */
function onPickImages(e: Event): void {
  const input = e.target as HTMLInputElement
  void addImages(Array.from(input.files ?? []))
  input.value = ''
}

/**
 * 当前模型能不能看图。
 *
 * `providers` 里带了每个模型的 `vision` 标记（缺省 false）。置灰图片按钮而不是
 * 让用户传完再被后端拒 —— 后端那层仍然保留，因为模型可能在会话中途被换掉。
 */
const currentModelVision = computed<boolean>(() => {
  const id = selectedModelId.value
  if (!id) return false
  for (const p of providers.value) {
    const m = p.models.find(x => x.id === id)
    if (m) return Boolean(m.vision)
  }
  return false
})
/**
 * 当前会话是不是正在跑。
 *
 * 从 `chatSessions` 推导，不是自己维护的布尔值 —— 多会话并行时，A 在跑不代表 B
 * 在跑。以前是一个全局 ref，切到 B 会显示成「B 也在生成」，而且停止按钮会去
 * 中止 B。
 */
const isStreaming = computed<boolean>(() => {
  if (!sessionId.value) return false
  const phase = chatSessions.get(sessionId.value).run.phase
  return phase === 'streaming' || phase === 'awaiting_approval'
})
const showThinking = ref(false)
const messagesContainer = ref<HTMLElement | null>(null)
/** 输入框：`i` 快捷键要能把光标送进去。 */
const inputEl = ref<HTMLTextAreaElement | null>(null)

/**
 * 指令补全：输入以 `#` 开头时弹候选面板（`#翻译` 就搜「翻译」）。
 * 没 `#` 开头就完全不搜、不弹。状态机在 composable 里，这里只接线。
 */
const instruction = useInstructionMode({
  setInput: v => {
    inputText.value = v
  },
})

/** 发送并存为指令；保存失败给出可见提示，但不影响发送。 */
async function saveAsInstruction(text: string): Promise<void> {
  inputText.value = text
  try {
    await createInstruction(text)
  } catch (e) {
    console.warn('保存指令失败:', e)
    ElMessage.error('保存指令失败')
  }
  await sendMessage()
}

/**
 * 语音输入：录完 → 转写 → **填进输入框**，不自动发。
 *
 * 不自动发是刻意的：中文同音错字常见，让用户看一遍再按 Enter 成本极低，
 * 而错字一旦发出去就得靠「重新生成」。录音和转写在 composable 里，
 * 这里只决定结果落到哪儿。
 */
const voice = useVoiceInput({
  onResult: text => {
    // 追加而不是覆盖：用户可能已经敲了几个字，直接顶掉会把它们弄丢
    inputText.value = inputText.value ? inputText.value + text : text
    inputEl.value?.focus()
  },
  onError: msg => ElMessage.error(msg),
})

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
  if (!sessionId.value) return []
  const run = chatSessions.get(sessionId.value).run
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
  if (!sessionId.value) return null
  const run = chatSessions.get(sessionId.value).run
  // 直接看 `error` 有没有值，不依赖 `phase` —— `done` 等后续事件都可能改 phase
  return run.error
})

/**
 * 本轮错误里需要引导用户去修的那类（目前只有 key / 模型配置要去设置页）。
 * 其余错误只显示文案，不给「修」的入口 —— 它们不是用户在这个页面能解决的。
 */
const errorAction = computed<{ label: string; to: string } | null>(() => {
  if (localRunError.value) return null
  const code = sessionId.value ? chatSessions.get(sessionId.value).run.errorCode : null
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
    if (sid === sessionId.value) {
      // 报错也走这里（`done` / `error` 都算结束）。出错时**不**响「完成音」：
      // 那一下等于告诉用户「好了」，而实际什么都没拿到。
      if (!chatSessions.get(sid).run.error) playSound('done')
    }
    // 结束后重新读库：落库的是真相，本地攒的那份只是过程。
    // 注意顺序 —— 先 reload 再 clearRun，否则界面会先闪一下空白再填上。
    if (sid === sessionId.value) void handleSelectSession(sid)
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
    if (sid !== sessionId.value) return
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
    if (sid !== sessionId.value) return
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

// 后端流程状态变了（走到新节点 / 结束）→ 重拉完整状态。
// 广播只当「有变化」的信号：choices 等字段还得从接口取全。
function onFlowState(f: { session_id: string; state: unknown }): void {
  if (f.session_id !== sessionId.value) return
  // 后端推进失败也会通过这条帧发出来（`{ running: false, error: "..." }`）。
  // 不弹出来的话，用户只会看到「界面卡住不动」，完全不知道为什么。
  const err = (f.state as { error?: string } | null)?.error
  if (err) {
    ElMessage.error(`流程推进失败：${err}`)
    return
  }
  void refreshFlowState(sessionId.value)
  // 流程里的「切模式」节点改的是后端的会话模式，前端那份 `modeId` 不会自己变。
  // 借这个「有变化」的信号顺带同步一次 —— 否则界面上模式名一直停着不动。
  void syncLiveMode(sessionId.value)
}
bus.on('flow_state', onFlowState)

// 后端以 user 身份落了新消息（典型是流程发的指令）→ 重拉会话。
// 自己打字发消息时前端已乐观插入，这里按「当前会话 + 非流式」才拉，
// 避免和正在跑的一轮抢消息列表。归一走 toUiMessages，不另写一份解析。
function onUserMessage(f: { session_id: string; message: unknown }): void {
  if (f.session_id !== sessionId.value) return
  if (isStreaming.value) return
  void handleSelectSession(sessionId.value)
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
const {
  showScrollBtn,
  stickToBottom,
  onScroll: onMessagesScroll,
  scrollToBottom,
  captureAnchor,
  restoreScroll,
  scrollToMessage,
} = useChatScroll(messagesContainer)

const roles = ref<Role[]>([])
provide('roles', roles)
const allTools = ref<ToolDef[]>([])

/**
 * 可选 SOP 列表，只给创建面板用。
 *
 * 和 `roles` 是两条独立的线：`roles` 还挂在旧的 `/api/roles` 上（本轮不动），
 * 而建会话走的是 SOP。等画布 / 角色设置那部分也迁过来，这两条线才能合并。
 * 只收 `ok === true` 的 —— 加载失败的 SOP 选中了也建不出来。
 */
const sops = ref<SopItem[]>([])

/**
 * 当前会话绑定的 SOP 名。`null` = 纯对话会话。
 *
 * 来源是会话详情（`session.sop_name`），切换会话时跟着刷新。
 * 画布弹窗靠它决定「编辑哪份 SOP」—— 没有 SOP 就没有图可画。
 */
const sessionSopName = ref<string | null>(null)

/** 当前 SOP 的显示标题（`spec.title`）。空就用 `sessionSopName` 本身。 */
const sessionSopTitle = ref<string | null>(null)

/**
 * 当前会话的 SOP 开了元工具吗。
 *
 * 决定「切模式」有没有意义 —— 没开元工具时模型看不见 `tool.invoke`，
 * 模式切了也不会有任何效果，界面上要明说。
 */
const sopMetaTools = ref(false)

const providers = ref<Provider[]>([])
const selectedModelId = ref<string>('')

/**
 * 本会话的工作目录。`null` = 没设 → 本机工具全部不可用。
 *
 * 与 `selectedModelId` 同一套：改了立刻 `pushLive`，下一次工具调用就在新目录里干活。
 */
const workspaceRoot = ref<string | null>(null)

// ── 信任度 ──────────────────────────────────────────────────────────────────
//
// 档位表由后端给（`GET /api/trust-levels`），前端**不复刻**那张表 —— 复刻的
// 那份必然和后端漂移。判档逻辑也全在后端，这里只负责显示和上报选择。

/**
 * 本会话的累计 token 消耗。
 *
 * 两条来源，口径必须一致，否则「刷新一下数字就变」：
 *  - 流式时由 `useChatStream` 逐条累加后端的 `usage` 事件；
 *  - 加载会话时从 `detail.messages` 每行的用量列求和（见 `handleSelectSession`）。
 *
 * 换会话 / 新建会话时**必须重置** —— 不重置就会把上一个会话的账挂到新的头上。
 */
const sessionUsage = ref<TokenUsage>({ ...EMPTY_USAGE })
/** 消耗明细面板是否展开 */
const showUsage = ref(false)

/** 10480 → "10.5k"。小于 1000 的数字原样显示 —— 补个 ".0k" 反而看不清。 */
function formatTokens(n: number): string {
  if (n < 1000) return String(n)
  if (n < 1_000_000) return `${(n / 1000).toFixed(1)}k`
  return `${(n / 1_000_000).toFixed(1)}M`
}

const trustLevels = ref<TrustSpec[]>([])
/** 用户没表过态时的档位。与后端 `trust::DEFAULT_LEVEL` 对齐 */
const DEFAULT_TRUST_LEVEL = 3
const trustLevel = ref<number>(DEFAULT_TRUST_LEVEL)

const showPluginModal = ref(false)
const loadingSession = ref(false)
/** 正在建会话（按钮防连点） */
const creatingSession = ref(false)
/** 新建角色弹窗（创建会话面板里的「＋ 新建角色」） */
const showCreateRole = ref(false)
/** 创建会话面板「编辑」某份 SOP 时用它单独开一个弹窗，别和会话里那个共用。 */
const showEditSop = ref(false)
/** 角色编辑面板开着吗 —— 顶部「角色设置」进去的 */
const showRoleEditor = ref(false)

/**
 * 会话列表弹窗（快捷键 `s`）。
 *
 * 原先它是常驻的左侧栏，小屏下那 280px 要吃掉大半个横向空间 —— 而切会话
 * 不是每分钟都在做的事，值不当。
 */
const showSessions = ref(false)
/** 会话列表实例：弹窗每次打开都让它重拉一次，关着期间可能有增删。 */
const sessionPanelRef = ref<{ reload: () => void } | null>(null)
watch(showSessions, open => {
  if (open) void sessionPanelRef.value?.reload()
})

// ── 上下文 token 估算 ──────────────────────────────────────────────────────
/** 当前窗口 + 标记下的上下文 token 估算（下一次发消息会喂进去的量） */
const contextTokens = ref<number | null>(null)

// ── 分支 ────────────────────────────────────────────────────────────────────
/** 当前分支 id；null = 根分支。 */
const activeBranchId = ref<string | null>(null)
/** 会话全部分支（根分支不在此列）。 */
const branches = ref<Branch[]>([])
/** 每条分支的标签：branch_id → 分叉点消息预览。 */
const branchLabels = ref<Record<string, string>>({})

// ── 上下文窗口 ──────────────────────────────────────────────────────────────
/** 窗口起点：轮次 ≤ 它的整轮排除（0 = 不排除）。 */
const winFrom = ref(0)
/** 简写终点：起点之后到这一轮（含）简写；再往后保留原文。 */
const winSummarize = ref(0)
/** 当前分支一共几轮 —— 面板上写「共 M 轮」给用户选边界用。 */
const totalTurns = ref(0)
/** 每轮 token：轮锚点 id → 估算值（目录上标注用）。 */
const turnTokens = ref<Record<string, number>>({})
/**
 * 轮号：轮锚点 id → 后端给的 turn_no（1-based）。
 *
 * 唯一来源，来自 `GET /api/sessions/:id/turns`。 */
const turnIndex = ref<Record<string, number>>({})
/** 只显示会进上下文的消息（主列表 + 右侧目录都过滤）。 */
const onlyInContext = ref(false)
/** 后端算好的上下文视图（「只看未排除」模式下照它渲染）。 */
const contextMessages = ref<ContextEntry[]>([])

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
  for (const e of contextMessages.value) {
    if (e.kind === 'original') {
      const m = byId.get(e.id)
      if (m) items.push({ key: m.id, msg: m })
    } else {
      items.push({ key: `${e.id}:${e.kind}`, entry: e })
    }
  }
  // 流式消息还没落库，`contextMessages` 里没有它，单独补到末尾
  for (const m of streamingMessages.value) items.push({ key: m.id, msg: m })
  return items
})

/**
 * 每条用户消息（= 一轮锚点）的**当前状态**，给右侧目录打标签用。
 *
 * 两个来源拼起来，顺序就是实际优先级：
 * 1. 用户手动标的 action（keep / exclude / summarize）—— 最高优先，
 *    渲染时也是先看标记再看窗口。
 * 2. 没标记的按窗口边界算：轮次 ≤ winFrom 排除，≤ winSummarize 简写，否则原文。
 *
 * 刻意**不读**后端的 `context_messages`：那里的 `kind` 说的是「喂进去长什么样」
 * （原文 / 合成简写 / 合成摘要），没有「用户标了保留」这种信息，也区分不出
 * 「窗口简写」和「手动简写」。
 */
const navStatuses = computed<Record<string, string>>(() => {
  const s: Record<string, string> = {}
  for (const m of messages.value) {
    const turnNo = turnIndex.value[m.id]
    if (turnNo === undefined) continue // 不是轮锚点（如 tool_result / 助手消息）
    if (m.action) {
      s[m.id] = m.action
    } else if (turnNo <= winFrom.value) {
      s[m.id] = 'exclude'
    } else if (turnNo <= winSummarize.value) {
      s[m.id] = 'summarize'
    } else {
      s[m.id] = 'original'
    }
  }
  return s
})

/**
 * 右侧目录列的是**所有轮锚点**，只把「被排除」的滤掉。
 *
 * 按 `turnIndex` 筛，不按 `role === 'user'` —— 后者混着 `tool_result` 行，
 * 那些不是轮，列出来会和后端轮号错位。
 *
 * 不能从 `displayItems` 反推：简写的轮在主列表里是合成条目（没有原消息
 * 对象），那样目录会连「没被排除、只是被简写」的轮一起弄丢。
 */
const navMessages = computed<Message[]>(() => {
  const anchors = messages.value.filter(m => turnIndex.value[m.id] !== undefined)
  if (!onlyInContext.value) return anchors
  return anchors.filter(m => navStatuses.value[m.id] !== 'exclude')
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
  () => scrollToBottom(),
)
// 流式那条的高度是在同一条消息里长出来的，长度不变但内容变了，得单独盯一次
watch(
  () => streamingMessages.value.map(m => m.content.length).join(','),
  () => scrollToBottom(),
)

// ── Plugins ─────────────────────────────────────────────────────────────────
// TODO 考虑抽离
// 这里持有的是**插件与会话级服务端状态**：插件列表、会话的实例绑定。
// 写请求由 `PluginModal` 自己发（它才拿得到失败详情），成功后 emit 回来覆盖
// 这里的副本 —— 面板上显示的东西始终是「服务端说的事实」。

const plugins = ref<PluginInfo[]>([])
const pluginsLoading = ref(false)
/** 本会话**明确写过**的实例绑定（不含系统自动解析出来的） */
const sessionBindings = ref<Record<string, string>>({})


async function refreshPlugins(): Promise<void> {
  // 只在第一次加载时显示「刷新中…」。3 秒一次的轮询也闪这个标签的话，
  // 面板会一直在闪，反而看不出什么时候是真的在加载。
  if (plugins.value.length === 0) pluginsLoading.value = true
  try {
    // 顺路把本会话的实例绑定一起拉回来：后端可能在**用户没操作时**自己改绑定
    // （`resolve` 规则 3：只剩一个在线实例就自动绑上它并写表），只靠面板打开时
    // 拷的那份快照会显示成过期值 —— 下拉里写着 A、实际执行的是 B。
    const res = await fetchPlugins(sessionId.value)
    plugins.value = res.plugins
    if (sessionId.value) sessionBindings.value = res.bindings
  } catch (e) {
    console.error('Failed to fetch plugins:', e)
  } finally {
    pluginsLoading.value = false
  }
}

// 面板打开时刷一次就够 —— 上下线现在走 WS 的连接级帧（`ServerFrame::PluginStatus`），
// 是真推送。以前靠 3 秒轮询是因为那个事件只能搭某次对话的 SSE 顺风车，
// 没对话在跑就收不到。
watch(showPluginModal, open => {
  if (open) refreshPlugins()
})

// 插件上下线现在走 WS 的连接级帧（`ServerFrame::PluginStatus`），不再是对话流的
// 搭车事件 —— 所以「没有对话在跑就收不到」这个老毛病没了。

// ── Composable ──────────────────────────────────────────────────────────────

// ── Data loading ────────────────────────────────────────────────────────────

async function loadRolesAndTools(): Promise<void> {
  // 三份数据各拉各的，**不要**放进同一个 `Promise.all`：
  // 任何一个失败都会让 `allTools` / `providers` 一起空掉，而它们空掉的后果
  // 不是「少个下拉」，是「所有工具都被判成离线」「模型选不了」——错得离谱
  // 又离原因很远。
  //
  // `/api/roles` 已经没有这个路由了，请求会落到 SPA fallback 拿到一份 HTML
  // （状态码还是 200，所以 `resp.ok` 拦不住，得等 `.json()` 才炸）。留着它
  // 只会稳定地把另外两个拖下水，所以直接不拉。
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
  await refreshPlugins()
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
    trustLevel.value = default_level
  } catch (e) {
    console.error('Failed to fetch trust levels:', e)
  }
}

async function refreshRoles(): Promise<void> {
  try {
    roles.value = await fetchRoles()
  } catch (e) {
    console.error('Failed to refresh roles:', e)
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

/**
 * 恢复期间不要往 URL 回写。
 *
 * 恢复时 `sessionId` 是一个一个填的，中途回写会把**还没读出来的那个参数**
 * 当成「没有」抹掉 —— 自己把自己的存档删了。
 */
let restoring = false

/** URL 里的单值 query。重复参数 / 缺省一律当没有 —— 不当数组解。 */
function queryValue(name: string): string {
  const v = route.query[name]
  return typeof v === 'string' ? v : ''
}

function syncUrl(): void {
  if (restoring) return

  const next: Record<string, string> = {}
  if (sessionId.value) next.session = sessionId.value

  // 没变就别动 history。否则每个 watch 触发都是一次真实的导航。
  if (queryValue('session') === (next.session ?? '')) return
  // replace 而非 push：换会话不该在后退历史里堆一长串，后退键应当离开本页，
  // 而不是在参数之间来回跳。
  router.replace({ query: next }).catch(e => console.error('Failed to sync URL:', e))
}

watch(sessionId, syncUrl)

/**
 * 从 URL 恢复。会话绑定的 SOP 由会话自己决定（`session.sop_name`），
 * URL 里不再记角色 —— 那套 id 已经不存在了。
 */
async function restoreFromUrl(): Promise<void> {
  restoring = true
  try {
    const sid = queryValue('session')
    if (sid && !(await handleSelectSession(sid))) {
      // 会话被删了 / id 是脏的：留在 URL 里会每次刷新都白失败一次
      sessionId.value = null
    }
  } finally {
    // 收尾这一次是**权威的**：无论上面成功与否，都把 URL 对齐到真实状态
    restoring = false
    syncUrl()
  }
}

onMounted(async () => {
  await loadRolesAndTools()
  // `loadWorkModes` 不在这里调 —— 此刻 `sessionSopName` 还是 null（要等
  // `restoreFromUrl` 把会话读出来才知道绑了哪份 SOP），调了必然空转。
  // 它由下面那个 watch 驱动。
  await restoreFromUrl()
  // 切回带草稿的会话时 inputText 可能已有值，watch 不会触发，这里补一次量高
  void nextTick(autoGrow)
})

// ── 会话级实时开关：改完立刻 PATCH，后端下一次 LLM call / 工具调用就生效 ──
//
// **没有「问答模式」了**：全局禁工具的开关已废。要限制工具，用工作模式 ——
// 那是可编辑的放行策略，比一个布尔开关精确得多。
//
// **也没有 `role_id`**：角色即流，进了会话就定死了，能切的只有工作模式。

/** 当前会话的工作模式。`null` = 跟随角色默认。 */
const modeId = ref<string | null>(null)

/** 全部工作模式（切换下拉的候选项）。带放行表，才能算出「这个模式用到哪些工具」。 */
const workModes = ref<{ id: string; name: string; tool_auto_run?: Record<string, boolean> }[]>([])

/**
 * 当前 SOP 的完整原件。
 *
 * 模式编辑器要的是一整个 `ModeDef`（含 `auto_run` /
 * `policies`），`workModes` 里只留了下拉用的那几项，不够。所以整份留着。
 *
 * 只读：这里是**会话那一侧**的视图，改模式走 `PATCH .../modes/{id}`，
 * 由后端决定写哪儿；前端不留草稿，也就不存在「谁来保存」的问题。
 */
const sopSpec = ref<SopSpec | null>(null)

/**
 * 当前模式里、此刻不在线的工具名。
 *
 * `/api/tools` 只返回**在线**工具 —— 插件下线时后端会把它的工具从注册表摘掉。
 * 于是「模式里有、工具表里没有」就等于「这个工具所属的插件掉了」。
 * 以前这种情况要等模型真的去调，才炸一句「没有名为 x 的工具」，用户看不出是插件下线。
 */
const offlineModeTools = computed<string[]>(() => {
  const auto = currentMode.value?.tool_auto_run
  if (!auto) return []
  const online = new Set(allTools.value.map(t => t.name))
  return Object.keys(auto).filter(n => !online.has(n)).sort()
})

/**
 * 当前生效的模式。
 *
 * `modeId` 为空 = 会话没覆盖，**不是「没有模式」** —— 后端 `load_mode` 这时
 * 会回退到 SOP 的 `default_mode`，实际跑的就是那个模式。所以这里也照同样的
 * 顺序取：会话覆盖 → SOP 默认。不兜底的话，界面会显示「跟随 SOP 默认」却没有
 * 名字、也没有编辑入口，而模式其实一直在用。
 */
const currentModeId = computed(
  () => modeId.value ?? sopSpec.value?.default_mode ?? null,
)

const currentMode = computed(() => {
  const id = currentModeId.value
  if (!id) return null
  return workModes.value.find(m => m.id === id) ?? null
})

/** 模式编辑弹窗。 */
const showModeEditor = ref(false)
const editingModeId = ref<string | null>(null)

/** 正在编辑的那个模式的完整定义（给模式编辑器用，`workModes` 里只有名字）。 */
const editingMode = computed<ModeDef | null>(() => {
  const id = editingModeId.value
  if (!id) return null
  return sopSpec.value?.modes?.[id] ?? null
})

function openModeEditor(id: string): void {
  editingModeId.value = id
  showModeEditor.value = true
}

/**
 * 拉当前 SOP 的模式表。
 *
 * 模式住在 `sop.yaml` 的 `modes` 里，没有独立的 `/api/work-modes` 了。
 * 没绑 SOP 就没有模式，控件不显示，不影响对话。
 */
async function loadWorkModes(): Promise<void> {
  const name = sessionSopName.value
  if (!name) {
    workModes.value = []
    sopSpec.value = null
    return
  }
  try {
    const d = await getSop(name)
    // 期间可能已经切走了，别把结果写到新会话头上。
    if (sessionSopName.value !== name) return
    sopSpec.value = d.spec ?? null
    const modes = d.spec?.modes ?? {}
    workModes.value = Object.entries(modes).map(([id, m]) => ({
      id,
      name: m.name,
      tool_auto_run: m.auto_run,
    }))
  } catch (e) {
    // 拉不到就只是没有下拉，不影响对话
    console.warn('加载 SOP 模式失败:', e)
  }
}

/**
 * 模式表跟着「当前会话绑定的 SOP」走。
 *
 * 必须是 watch 而不是 `onMounted` 里直接调一次：挂载那一刻 `sessionSopName`
 * 还没被 `handleSelectSession` 填上（那是异步的），提前调必然拿到空表，
 * 之后又不会重来 —— 结果就是 SOP 明明配了一堆模式，界面上一个都不显示。
 *
 * `immediate: true` 兜住「URL 里已经带着 session」的刷新场景。
 */
watch(sessionSopName, () => { void loadWorkModes() }, { immediate: true })

/** 把后端此刻的会话模式同步到本地 —— 流程里的「切模式」节点改的就是它。 */
async function syncLiveMode(sid: string): Promise<void> {
  try {
    const res = await fetch(`/api/sessions/${sid}`)
    if (!res.ok) return
    const detail = await res.json()
    modeId.value = detail.live?.mode_id ?? null
  } catch (e) {
    // 同步失败只是显示旧值，不影响对话
    console.warn('同步工作模式失败:', e)
  }
}

/** 空字符串 = 「跟随角色默认」，要转成 `null` —— 两者含义不同。 */
function onModePick(e: Event): void {
  const v = (e.target as HTMLSelectElement).value
  modeId.value = v || null
  void pushLive({ mode_id: modeId.value })
}

/** 把变化推给后端。失败只提示，不回滚本地值 —— 用户下次改动会再试一次。 */
async function pushLive(patch: Partial<SessionLive>): Promise<void> {
  if (!sessionId.value) return
  // 加载 / 从 URL 恢复期间的回填不是用户操作，推回去纯属自己打自己
  if (restoring || loadingSession.value) return
  try {
    await setSessionLive(sessionId.value, patch)
  } catch (e) {
    console.warn('会话实时开关同步失败', e)
  }
}

watch(showThinking, (v) => { void pushLive({ thinking: v }) })
watch(selectedModelId, (v) => { if (v) void pushLive({ model_id: v }) })
// 工作目录：`null` 也要推（那是「清空」），所以不能像 model_id 那样判空。
// 用 `workspaceRoot.value` 而不是形参 `v` —— `Partial<SessionLive>` 里 `null`
// 和 `undefined` 一个意思，容易误判成「没改」。
watch(workspaceRoot, () => { void pushLive({ workspace_root: workspaceRoot.value }) })
// 模式只能由流程推（用户的切换走 `onModePick` 自己推），所以这里不挂 watch。

// ── Session management ──────────────────────────────────────────────────────

/**
 * 拉每轮的轮次编号 + token 估算。总轮数 = 数组长度（1-based 编号，
 * 和窗口边界同一套口径），每轮 token 按目录行显示。
 *
 * `turnIndex` 是**唯一的轮号来源**：目录配色、`共 M 轮`、「排除至此 / 简写至此」
 * 提交的边界全部读它。前端不要再用 `filter(role === 'user')` 的下标去数轮
 * —— 后端 `split_turns` 的轮与「user 消息」不是一回事（首条非用户输入有兜底轮）。
 */
async function refreshTotalTurns(): Promise<void> {
  if (!sessionId.value) {
    totalTurns.value = 0
    turnTokens.value = {}
    turnIndex.value = {}
    return
  }
  try {
    const turns = await fetchSessionTurns(sessionId.value)
    totalTurns.value = turns.length
    const m: Record<string, number> = {}
    const idx: Record<string, number> = {}
    for (const t of turns) {
      m[t.anchor_id] = t.tokens
      idx[t.anchor_id] = t.turn_no
    }
    turnTokens.value = m
    turnIndex.value = idx
  } catch (e) {
    console.error('Failed to fetch session turns:', e)
  }
}

/** 拉当前会话的上下文 token 估算（受窗口 + 标记影响）。失败静默，保持旧值。 */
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

/** 给一条消息设标记（null = 清除）。成功后本地更新 + 重拉 token 估算。 */
async function handleSetAction(messageId: string, action: MessageAction | null): Promise<void> {
  if (!sessionId.value) return
  try {
    await setMessageAction(messageId, action)
    // 本地立即反映（列表不等往返）：然后重载会话，让后端重算上下文视图 ——
    // 否则「只看未排除」下标记完，列表不会立即跟着变。
    const m = messages.value.find(x => x.id === messageId)
    if (m) m.action = action
    await handleSelectSession(sessionId.value)
  } catch (e) {
    console.error('Failed to set message action:', e)
  }
}

/** 拉会话的分支列表 + 给每分支算标签（分叉点消息预览）。 */
async function refreshBranches(): Promise<void> {
  if (!sessionId.value) {
    branches.value = []
    branchLabels.value = {}
    return
  }
  try {
    const r = await listBranches(sessionId.value)
    branches.value = r.branches
    // 名称用稳定的序号（分支创建顺序），不依赖分叉点消息是否还在当前视图里。
    const labels: Record<string, string> = {}
    r.branches.forEach((b, i) => { labels[b.id] = `分支 ${i + 1}` })
    branchLabels.value = labels
  } catch (e) {
    console.error('Failed to list branches:', e)
  }
}

/** 从一条消息分叉出新分支并切过去。 */
async function handleFork(messageId: string): Promise<void> {
  if (!sessionId.value) return
  try {
    await createBranch(sessionId.value, messageId)
    await handleSelectSession(sessionId.value)
  } catch (e) {
    console.error('Failed to fork:', e)
  }
}

/** 切换当前分支。 */
async function handleSwitchBranch(branchId: string | null): Promise<void> {
  if (!sessionId.value) return
  try {
    await setActiveBranch(sessionId.value, branchId)
    await handleSelectSession(sessionId.value)
  } catch (e) {
    console.error('Failed to switch branch:', e)
  }
}

/** 批量给拖选出来的轮锚点设标记（null = 清除）。 */
async function handleBulkAction(ids: string[], action: MessageAction | null): Promise<void> {
  if (!sessionId.value || !ids.length) return
  try {
    await setMessageActions(ids, action)
    await handleSelectSession(sessionId.value)
  } catch (e) {
    console.error('Failed to set message actions:', e)
  }
}

/** 设窗口两个轮次边界。改完重载会话：`in_context` 要按新窗口重算。 */
async function handleSetWindows(from: number, summarize: number): Promise<void> {
  if (!sessionId.value) return
  try {
    await setWindows(sessionId.value, from, summarize)
    await handleSelectSession(sessionId.value)
  } catch (e) {
    console.error('Failed to set windows:', e)
  }
}

// 上下文估算要跟着对话走：每轮结束（含出错 / 撞上限 / 手动停止）都重拉一次，
// 否则头部那颗 chip 会停在发消息之前的值。所有结束态都会把 `isStreaming`
// 置回 false，所以盯这一个信号就够，不必在每个 onDone/onError 里各接一次。
//
// 轮表也要一起重拉：`turnIndex` 只在 `/turns` 回来后才填，而这一轮锚点
// （用户发出的那条）在流式**开始**时就已在 `messages` 里了 —— 不重拉的话
// 目录里这一轮要等到下一次切会话才冒出来。
watch(isStreaming, streaming => {
  if (!streaming) {
    void refreshContextTokens()
    void refreshTotalTurns()
  }
})

/**
 * 返回是否真的切过去了 —— `restoreFromUrl` 靠它决定要不要把失效的 id
 * 从 URL 里清掉。
 */
async function handleSelectSession(sid: string): Promise<boolean> {
  // 同一个会话的重载（标标记 / 切分支 / 外部落消息）不该把用户拽到底部，
  // 也不该重置吸底开关 —— 换成别的会话才重新开始，直接吸底。
  const sameSession = sessionId.value === sid
  if (sameSession) captureAnchor()
  loadingSession.value = true
  try {
    const detail = await fetchSession(sid)
    // 拿到数据再认账：加载失败（会话没了）就不该把它记成当前会话。
    // 未读/角标靠 active 判定，切过来即清未读。
    chatSessions.setActive(sid)
    sessionId.value = detail.session.id
    // 画布靠它知道要编辑哪份 SOP。纯对话会话这里是 null。
    sessionSopName.value = detail.session.sop_name ?? null
    activeBranchId.value = detail.session.active_branch_id ?? null
    winFrom.value = detail.session.win_from
    winSummarize.value = detail.session.win_summarize
    // 实例绑定跟着会话走 —— 不重置的话，切过来会带着上一个会话的绑定显示
    sessionBindings.value = detail.plugin_bindings ?? {}
    // 信任度跟着会话走：不重置的话，切过来会带着
    // 上一个会话的档位显示，而控件又会照它去写
    trustLevel.value = detail.trust_level ?? DEFAULT_TRUST_LEVEL
    // 实时开关存在于后端内存里，刷新页面后靠它恢复 —— 不回填的话，
    // 用户改完工作模式一刷新就「回去了」，而服务端其实还开着。
    // `null` 与「没覆盖」是同一个意思，不要抹平成空字符串。
    modeId.value = detail.live?.mode_id ?? null
    showThinking.value = detail.live?.thinking ?? showThinking.value
    if (detail.live?.model_id) selectedModelId.value = detail.live.model_id
    // 工作目录同样不能抹平 null：`null` 就是「没设」，工具要因此不可用。
    workspaceRoot.value = detail.live?.workspace_root ?? null
    // 头部标题和「元工具是否开启」都要从 SOP 本体拿。
    // 列表接口（`/api/sops`）只给了 title，没有 meta_tools —— 得读一次详情。
    // 读失败就不改这两项，界面退回「用名字显示 / 当作没开元工具」，
    // 不影响对话本身。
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
    // 库里存的是**传输层的行布局**（tool_result 单独成行、工具名是 API 名），
    // 不能直接当 UI 用 —— 见 `toUiMessages` 的说明。归一后得到的形状与
    // `useChatStream` 实时流出的形状一致，审批状态也一并算好了。
    messages.value = toUiMessages(detail.messages, allTools.value)
    // 整份列表被换掉了，视口会跳回顶部。分两种情况收尾：
    // - 切到别的会话：历史通常撑满一屏，直接吸底（`showScrollBtn` 只在 scroll
    //   事件里算，不滚的话连「回到底部」的入口都没有）。
    // - 同一会话重载（标标记等）：滚回用户原来看着的那条，别把人拽走。
    if (sameSession) {
      restoreScroll()
    } else {
      stickToBottom.value = true
      scrollToBottom(true)
    }
    contextMessages.value = detail.context_messages ?? []
    // 轮数 / 轮号**只有后端算得出**（兜底轮、tool_result 不算轮），本地
    // `filter(role === 'user')` 的下标会跟后端差位 —— 不要在这里自己数。
    // `refreshTotalTurns` 会填 `totalTurns` + `turnIndex` + `turnTokens`。
    void refreshTotalTurns()
    // 预览**不进 DB**（历史里只有原始参数），所以上面这一行只能重建出「有待审批」，
    // 重建不出卡片上那块效果 —— 逐个补取回来。异步、不 await、失败静默：补不上
    // 就显示参数，审批不受影响。
    refetchPreviews()
    // 累计消耗从历史里**重新推**，不留着上一个会话的账。用求和而不是信一个
    // 存起来的计数：用量是每条消息的属性，求和不会和明细对不上。
    sessionUsage.value = detail.messages.reduce<TokenUsage>(
      (acc, m) => ({
        input_tokens: acc.input_tokens + (m.input_tokens ?? 0),
        output_tokens: acc.output_tokens + (m.output_tokens ?? 0),
        cache_read_input_tokens: acc.cache_read_input_tokens + (m.cache_read_input_tokens ?? 0),
        cache_creation_input_tokens:
          acc.cache_creation_input_tokens + (m.cache_creation_input_tokens ?? 0),
      }),
      { ...EMPTY_USAGE },
    )
    // 上下文 token 估算跟着窗口 + 标记走，切会话后重新拉
    void refreshContextTokens()
    void refreshTotalTurns()
    // 分支列表也要跟着会话重拉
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
 * SOP 即流：`POST /api/sessions` �� `sop_name` 之后，后端在同一个事务里把
 * 会话的起点（SOP 的 `entry`）一起写好了，**不需要**再单独启动流程。
 * 早先那条 `startRoleFlow` 是给「先建空会话、再挂流」的旧模型用的，现在
 * 那套接口已经删了。
 */
async function handleCreateSession(
  sopName: string,
  title: string,
  workspaceRoot: string | null = null,
): Promise<void> {
  if (creatingSession.value) return

  creatingSession.value = true
  try {
    const session = await createSession({ sopName, title, workspaceRoot })

    const ok = await handleSelectSession(session.id)
    if (!ok) throw new Error('会话创建后加载失败')
  } catch (e) {
    ElMessage.error(`创建会话失败：${e instanceof Error ? e.message : String(e)}`)
  } finally {
    creatingSession.value = false
  }
}

/** 删掉的正好是当前会话 → 界面回到创建面板。 */
function handleSessionDeleted(sid: string): void {
  if (sid === sessionId.value) handleNewSession()
}

/** 顶部「角色设置」：打开角色编辑弹窗。 */
function openRoleEditor(): void {
  showRoleEditor.value = true
}

/** 创建会话面板上的「＋ 新建 SOP」：复用同一个 create 模式弹窗。 */
function openCreateRole(): void {
  showCreateRole.value = true
}

/**
 * 卡片上的「编辑」：打开同一份弹窗，但要先把它指向要编的那份 SOP。
 *
 * 弹窗是 `edit` 模式，靠 `:sopName` 决定编辑谁 —— 所以不能复用
 * `sessionSopName`（当前会话的），那会在没会话时是 null、有会话时是别人。
 */
const editTargetSop = ref<string | null>(null)

function openEditSop(sopName: string): void {
  editTargetSop.value = sopName
  showEditSop.value = true
}

/**
 * 保存角色后刷新。
 *
 * SOP 就是角色的升级版，所以这里刷的是 `sops` 列表，不是 `roles`。
 */
async function refreshRolesAndRole(): Promise<void> {
  await refreshSops()
}

/** 新建 SOP 保存后：刷新列表。新 SOP 要用户在创建面板里选中才会用来建会话。 */
async function handleRoleCreated(): Promise<void> {
  await refreshSops()
}

function handleNewSession(): void {
  // 同样不拦：旧会话在后台继续跑，运行时状态留在 `chatSessions` 里，切回去还在。
  // 新会话还没 id，active 置空 —— 此后旧会话的动静才会被算成未读。
  chatSessions.setActive(null)
  sessionId.value = null
  messages.value = []
  inputText.value = ''
  // 还没落库的会话没有绑定
  sessionBindings.value = {}
  trustLevel.value = DEFAULT_TRUST_LEVEL
  // 窗口边界属于**那条会话**，不是组件：不重置就会带着上一条会话的画法，
  // 新会话第一轮被标成「简写止 1」，而它在库里是 0。轮数 / 每轮 token 同理。
  winFrom.value = 0
  winSummarize.value = 0
  totalTurns.value = 0
  turnTokens.value = {}
  turnIndex.value = {}
  contextTokens.value = null
  contextMessages.value = []
  branches.value = []
  branchLabels.value = {}
  activeBranchId.value = null
  sessionUsage.value = { ...EMPTY_USAGE }
}



// ── Helpers ─────────────────────────────────────────────────────────────────

function uid(): string {
  return Math.random().toString(36).slice(2, 10)
}

// ── Tool approval ───────────────────────────────────────────────────────────

/**
 * 全屏预览里正看着的那个 tool_use 块；`null` = 弹窗关着。
 *
 * 存的是**块本身**（响应式代理）而不是它的快照：用户在弹窗里点了批准，卡片上
 * 的状态要跟着变，弹窗里那几个按钮也得跟着消失。存快照就得手工同步两处状态。
 */
const previewBlock = ref<{ block: ToolUseBlock; messageId: string } | null>(null)

/** 预览弹窗实例：Esc 的层级判定在它内部（先退理由输入、再退出弹窗） */
const previewModalRef = ref<{ onKeydown: (e: KeyboardEvent) => void } | null>(null)

/**
 * 把当前会话里**待审批、且库里没带预览**的工具重新问一遍预览。
 *
 * 预览现在**随消息落库**，所以对新数据这是空操作。它只为**旧数据**兜底：
 * 落库之前存下的历史里没有预览字段，那种才需要重新问插件。每块各自异步、
 * 各自失败，互不影响；失败就是没有预览。
 */
function refetchPreviews(): void {
  const sid = sessionId.value
  if (!sid) return
  for (const msg of messages.value) {
    for (const block of msg.content) {
      if (block.type !== 'tool_use' || block.approvalStatus !== 'pending') continue
      // 预览已随消息落库 → 不必再问一遍
      if (block.previewData !== undefined) continue
      void fetchToolPreview(sid, block.id).then(preview => {
        if (preview.preview_data !== undefined) block.previewData = preview.preview_data
      })
    }
  }
}

function openPreview(msg: Message, block: ToolUseBlock): void {
  previewBlock.value = { block, messageId: msg.id }
}

function closePreview(): void {
  previewBlock.value = null
}

/**
 * 待审批的工具调用（按出现顺序）。给 y/n 快捷键用：一轮里可能挂好几张卡，
 * 一律先答最早那张，答完再轮到下一个。
 */
const firstPending = computed<{ toolId: string; messageId: string } | null>(() => {
  // 必须走 `visibleMessages`：正在跑的这一轮在 RunState 里，不在 `messages`，
  // 只看 `messages` 会永远找不到待审批的卡。
  for (const m of visibleMessages.value) {
    for (const b of m.content) {
      if (b.type === 'tool_use' && b.approvalStatus === 'pending') {
        return { toolId: b.id, messageId: m.id }
      }
    }
  }
  return null
})

function handleApprove(tool_use_id: string, messageId: string): void {
  // 用户已经在跟前处理这笔审批了 —— 9 秒的提醒到此为止，且本轮不再响起来
  // （后端接着跑，下一帧还会来，光停一次压不住）。
  muteSound('alert')
  // 正在生成的那条消息在 `RunState` 里，不在 `messages.value` —— 所以不能像
  // 以前那样先 find 再改 `messages`（find 不到会直接 return，请求都发不出去）。
  // 本地状态由 reducer 收 `tool_result` 时更新，这里只负责把请求发出去。
  //
  // 先标「执行中」再发请求：工具可能要跑很久，这段时间按钮必须消失，
  // 否则用户会点第二下。真结果回来时 reducer 会用 `tool_result` 覆盖它。
  if (sessionId.value) {
    chatSessions.apply(sessionId.value, chatSessions.get(sessionId.value).lastSeq, {
      type: 'tool_approval_settling',
      toolUseId: tool_use_id,
    })
  }
  approveTool(sessionId.value!, messageId, tool_use_id, true)
    .then(res => {
      if (!res.live && sessionId.value) startResume()
    })
    .catch(console.error)
}

/**
 * 拒绝一次调用。与批准同一个形状，只是不带理由也能走。
 *
 * 从全屏预览里直接拒绝时走这条 —— 那里的理由输入是弹窗自己的，不复用卡片上
 * 那个（两处各有一个输入框，但状态收敛在 `approvalStatus` 上，不会打架）。
 */
function denyTool(messageId: string, tool_use_id: string, reason?: string): void {
  // 和 `handleApprove` 一样：拒绝也算「已经看到这笔审批」，铃声该停并封一段
  muteSound('alert')
  if (!sessionId.value) return
  // 同 `handleApprove`：先标执行中，按钮立刻消失。
  chatSessions.apply(sessionId.value, chatSessions.get(sessionId.value).lastSeq, {
    type: 'tool_approval_settling',
    toolUseId: tool_use_id,
  })
  // 同上：不 find 不手动改 `messages`，直接发请求。
  approveTool(sessionId.value, messageId, tool_use_id, false, reason)
    .then(res => {
      if (!res.live && sessionId.value) startResume()
    })
    .catch(console.error)
}

// ── Streaming ───────────────────────────────────────────────────────────────

async function sendMessage(): Promise<void> {
  const text = inputText.value.trim()
  const pending = pendingImages.value
  // 有图没字也是合法的一轮（只发图问「这是什么」）。
  if ((!text && pending.length === 0) || isStreaming.value) return
  inputText.value = ''
  const attached = pending.map(p => p.assetId)
  pendingImages.value = []

  const content: any[] = []
  // 顺序与后端一致：图在前、文字在后。
  for (const p of pending) {
    content.push({ type: 'image', asset_id: p.assetId, media_type: p.mediaType, w: p.width, h: p.height })
  }
  if (text) content.push(plainBlock(text))

  messages.value.push({
    id: uid(),
    role: 'user',
    content,
    timestamp: Date.now(),
  })

  // 自己发的消息一定要看见 → 强制吸底，同时把开关打开
  scrollToBottom(true)

  // 第一步：消息走 POST body 落库，换回 session_id。
  // 消息不能再进 URL —— 长消息会被 HTTP 层 431/414 拒掉（见 postMessage）。
  let sid: string
  let inFlow = false
  try {
    const res = await postMessage(
      sessionId.value,
      text,
      sessionId.value ? undefined : sessionBindings.value,
      attached,
    )
    sid = res.session_id
    inFlow = Boolean((res as { flow?: boolean }).flow)
  } catch (e) {
    messages.value.push({
      id: uid(),
      role: 'assistant',
      content: [plainBlock(`执行失败：${e instanceof Error ? e.message : String(e)}`)],
      timestamp: Date.now(),
    })
    return
  }

  if (!sessionId.value) {
    sessionId.value = sid
    // 刚建出来的会话：绑定保留本地已选的，后端也写了同一份
    // 档位是在会话存在**之前**选的，那时没地方可写。会话刚落库，补一次。
    // fire-and-forget：写失败不影响本轮（query 里已经带着档位了），
    // 只是下次刷新会退回默认档。
    setTrustLevel(sid, trustLevel.value).catch(e =>
      console.error('Failed to persist trust level:', e),
    )
  }

  // 第二步：先启动，再订阅。
  //
  // 顺序不能反 —— 反了后端还没有 run，订阅只会回一句「该会话没有进行中的对话」，
  // 而且它**不会自动重试**，整轮都收不到事件，只能刷新页面才看得见。
  //
  // `startRun` 返回的 promise 在后端建好 run 之后才兑现，所以 `await` 之后订阅
  // 一定成功。晚订阅也不会丢 `message_start`：事件存在 run 的缓冲区里，
  // 订阅时从 `persisted` 之后补发。
  //
  // 流程通道例外：消息已被流程执行器接手，它自己起 run，前端不再开流。
  if (inFlow) {
    refreshFlowState(sid)
    return
  }

  await startRunSafely(sid)
}

/**
 * 发起一轮，并把失败**显示出来**。
 *
 * 以前这里是 `.catch(e => console.error(...))` —— 后端返回 400（比如当前模型
 * 不支持图片输入）时，错误只进了浏览器控制台，界面上什么都不发生。用户看到的
 * 就是「消息发出去了，然后没了」，完全无从判断该改什么。
 */
async function startRunSafely(sid: string): Promise<void> {
  console.log("start Run Safely");
  localRunError.value = null
  try {
    await startRun(sid, {
      thinkingEnabled: showThinking.value,
      modelId: selectedModelId.value,
      trustLevel: trustLevel.value,
    })
  } catch (e) {
    localRunError.value = e instanceof Error ? e.message : String(e)
    console.error('Failed to start run:', e)
  }
}

/**
 * ── 流程 ──
 *
 * 弹窗、运行态卡片全在 composable 里；这里只接线。
 */
const {
  showDialog: showFlowDialog,
  flowChoices,
  flowHint,
  choiceEpoch,
  flowState,
  awaitingInput,
  refreshFlowState,
  pickChoice,
  submitInput,
} = useFlowEditor()
/** 流程状态跟着 sessionId 走：首次挂载时它是 null（onMounted 拉不到），
 *  真正的 id 是 handleSelectSession 里 fetchSession 之后才赋值的。 */
watch(sessionId, sid => void refreshFlowState(sid), { immediate: true })

/**
 * 换档位。只影响**下一轮** —— 本轮的上限已经在开流时定死了。
 * 会话已存在就顺手落库；新会话还没有行可写，等 `sendMessage` 里补。
 */
function changeTrustLevel(level: number): void {

  trustLevel.value = level
  if (sessionId.value) {
    setTrustLevel(sessionId.value, level).catch(e =>
      console.error('Failed to persist trust level:', e),
    )
  }
}

function trustLabel(level: number): string {
  return trustLevels.value.find(t => t.level === level)?.label ?? `${level} 档`
}

/**
 * 从上一次的断点接着跑。
 *
 * 走的是**发一条 user 消息**这条路，而不是「原会话重开流、不发消息」：
 * 后者会让历史以 assistant 结尾，那是 prefill 语义，**开着 extended thinking
 * 时会被 API 拒**，而这个功能整个就是管思考预算的。
 *
 * 代价是界面上会多一个「继续」气泡 —— 那正是用户今天手打的内容，只是省了打字。
 */
async function continueTurn(): Promise<void> {
  if (isStreaming.value || !sessionId.value) return
  inputText.value = '继续'
  await sendMessage()
}

async function startResume(): Promise<void> {
  if (!sessionId.value || isStreaming.value) return
  const sid = sessionId.value
  // 先启动再订阅，理由同 `sendMessage`
  await startRunSafely(sid)
}

function stopStreaming(): void {
  // 关流不再等于中断 —— loop 在后端跑，必须显式发一个 abort。
  if (sessionId.value) {
    abortRun(sessionId.value).catch(e => console.error('Failed to abort:', e))
  }
}

/**
 * 把输入框里那句话交给「等输入」的流程节点。
 *
 * 先清空再等结果 —— 拼好的整段由后端落库并广播出来，本地不留副本。
 */
async function sendFlowInput(): Promise<void> {
  const text = inputText.value.trim()
  if (!text) return
  inputText.value = ''
  await submitInput(text, sessionId.value)
}

/** 输入框提示语。流程等输入时要说清「这次要什么」。 */
const inputPlaceholder = computed(() => {
  if (!awaitingInput.value) return '输入消息，Enter 发送（# 调指令）...'
  const hint = awaitingInput.value.config?.input_hint
  return typeof hint === 'string' && hint.trim() ? hint : '这次要做什么（回车继续）'
})

function handleKeydown(e: KeyboardEvent): void {
  // 流程在等一句话时，输入框是交给流程的：Enter = 提交给节点，不是发给对话。
  if (awaitingInput.value) {
    if (e.key === 'Enter' && !e.shiftKey) {
      e.preventDefault()
      void sendFlowInput()
    }
    return
  }
  // 指令补全面板在显示时优先消费：Esc / Ctrl+j/k / Enter
  if (instruction.handleKey(e)) return
  // Ctrl+Enter：发送并存为指令（文档五节）
  if (e.key === 'Enter' && e.ctrlKey) {
    e.preventDefault()
    if (inputText.value.trim()) void saveAsInstruction(inputText.value.trim())
    return
  }
  if (e.key === 'Enter' && !e.shiftKey) {
    e.preventDefault()
    sendMessage()
  }
}

/** 自动长高封顶的行数；超过就开始内部滚动 */
const MAX_INPUT_ROWS = 8

/**
 * 输入框自动长高：先归零量出真实内容高度，再撑开，超过 MAX_INPUT_ROWS 行就封顶。
 *
 * 必须先把 `height` 设成 'auto' 再读 `scrollHeight`，否则那个值会带着上一次
 * 的内联高度，只增不减 —— 删字时框不会缩回去。
 */
function autoGrow(): void {
  const el = inputEl.value
  if (!el) return
  el.style.height = 'auto'
  const lineHeight = parseFloat(getComputedStyle(el).lineHeight) || 22
  const maxHeight = lineHeight * MAX_INPUT_ROWS
  el.style.height = `${Math.min(el.scrollHeight, maxHeight)}px`
  // 封顶后允许内部滚动，否则超出的内容看不到
  el.style.overflowY = el.scrollHeight > maxHeight ? 'auto' : 'hidden'
}

/**
 * 输入框内容变化。
 *
 * 内容始终同步到 `inputText`（输入框永远是要发出去的那句话），
 * 然后交给补全模块刷新候选。
 */
function handleInput(e: Event): void {
  const el = e.target as HTMLTextAreaElement
  inputText.value = el.value
  instruction.type(el.value)
}

// 程序改值（选候选、发送后清空、语音填入、“继续”）不走 @input，
// 统一在 watch 里重算高度，避免出现“字变多了框没长、字清空了框没缩”。
watch(inputText, () => void nextTick(autoGrow))

/**
 * 全局快捷键。接线都在这里，判定规则在 `useCommands` 里。
 *
 * 裸字母（`y` / `n` / `t` / `c` / `i`）只在**不在输入框里打字**时生效，这是
 * 注册表的既定规则（`allowInInput` 不声明就不抢输入）。
 */
const { register: registerCommands, holdScope, available: availableCommands } = useCommands()

registerCommands(
  {
    id: 'chat.approve',
    keys: ['y'],
    scope: 'chat',
    desc: '批准这次工具调用',
    when: () => firstPending.value !== null,
    run: () => {
      const pending = firstPending.value
      if (pending) handleApprove(pending.toolId, pending.messageId)
    },
  },
  {
    id: 'chat.deny',
    keys: ['n'],
    scope: 'chat',
    desc: '拒绝这次工具调用',
    when: () => firstPending.value !== null,
    run: () => {
      const pending = firstPending.value
      if (pending) denyTool(pending.messageId, pending.toolId)
    },
  },
  {
    id: 'chat.toggleThinking',
    keys: ['t'],
    scope: 'chat',
    desc: '切换思考模式',
    run: () => {
      showThinking.value = !showThinking.value
    },
  },
  {
    id: 'chat.sessions',
    keys: ['s'],
    scope: 'chat',
    desc: '会话列表',
    run: () => {
      showSessions.value = true
    },
  },
  {
    id: 'chat.stop',
    keys: ['c'],
    scope: 'chat',
    desc: '中断本轮回复',
    when: () => isStreaming.value,
    run: () => stopStreaming(),
  },
  {
    id: 'chat.focusInput',
    keys: ['i'],
    scope: 'chat',
    desc: '聚焦输入框',
    // 流式中输入框是 disabled 的，聚焦了也打不了字，不如不响
    when: () => !!inputEl.value && !inputEl.value.disabled,
    run: () => inputEl.value?.focus(),
  },
  {
    id: 'chat.blurInput',
    keys: ['Escape'],
    scope: 'chat',
    desc: '取消聚焦',
    allowInInput: true,
    /*
     * `when` 卡死到**聊天输入框本身**，而不是「在任何输入框里」。
     *
     * 理由：拒绝理由框（`MessageItem`）自己绑了 Esc 用来取消。它的 keydown 会
     * 冒泡到 window，如果这里只写 `allowInInput: true`，用户按一下 Esc 会
     * 同时触发「取消拒绝」和「输入框失焦」—— 一次退两层。`activeElement` 是
     * 唯一能分清这两个框的东西。
     */
    when: () => document.activeElement === inputEl.value,
    run: () => inputEl.value?.blur(),
  },
  {
    id: 'chat.voice',
    keys: ['v'],
    scope: 'chat',
    desc: '语音输入',
    /*
     * 和麦克风按钮走同一个 `toggle()` —— 快捷键不该有第二套行为。
     * 流式中不让开：按钮那边也是禁用的，两处必须一致，否则会出现
     * 「按钮灰着但按 v 能录」。
     *
     * 转写中再按 v 什么都不会发生（`toggle` 自己忽略），这是对的：
     * 上传已经在跑，反悔没有意义。
     */
    when: () => !isStreaming.value,
    run: () => voice.toggle(),
  },
  {
    id: 'modal.escape',
    keys: ['Escape'],
    scope: 'modal',
    desc: '关闭弹窗',
    // 弹窗里的输入框（拒绝理由、面板搜索框）也要能 Esc 关掉
    allowInInput: true,
    /*
     * 谁开着就关谁，从深到浅：预览 → 会话列表。
     *
     * 全屏预览内部还有「理由输入」这一层，Esc 要先退那一层再退弹窗 —— 层级
     * 判定留在组件里，这里只转发。注册表管「谁收到」，组件管「收到之后退哪一层」。
     */
    run: () => {
      if (previewBlock.value) {
        previewModalRef.value?.onKeydown(new KeyboardEvent('keydown', { key: 'Escape' }))
      } else if (showSessions.value) {
        // el-dialog 自己也认 Esc，但只在焦点在弹窗内时才生效 ——
        // 焦点还留在输入框的话，只有这里关得掉它
        showSessions.value = false
      }
    },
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
let releaseModalScope: (() => void) | null = null
watch(
  () => !!(showRoleEditor.value || showPluginModal.value || showSessions.value),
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
  bus.off('flow_state', onFlowState)
  bus.off('user_message', onUserMessage)
  bus.off('plugin_status', onPluginStatus)
  agentSocket.close()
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
      v-if="!sessionId"
      :sops="sops"
      :creating="creatingSession"
      @create="handleCreateSession"
      @createSop="openCreateRole"
      @editSop="openEditSop"
      @openSessions="showSessions = true"
      @deleted="refreshSops"
    />

    <main v-else class="chat-view">
      <div class="chat-header">
        <h1><Icon name="agent" :size="18" /> {{ sessionSopTitle || sessionSopName || '未绑定 SOP' }}</h1>

        <!-- 角色 = 流：提示词就是这张流的「人设」，放在顶部随手可改 -->
        <button class="hdr-link" title="编辑当前角色的提示词与工具" @click="openRoleEditor">角色配置</button>

        <!-- 会话列表入口：没有按钮的话用户只能靠快捷键 `s` 摸到它 -->
        <button class="hdr-link" title="切换会话（快捷键 s）" @click="showSessions = true">会话</button>

        <button class="hdr-link" title="查看插件与实例绑定" @click="showPluginModal = true">插件</button>

        <BranchSwitcher
          v-if="sessionId"
          :activeBranchId="activeBranchId"
          :branches="branches"
          :branchLabels="branchLabels"
          @switch="handleSwitchBranch"
        />

        <!--
          token 消耗：一个块里两段读数 —— 总消耗（本会话累计）与上下文
          （下一次发消息实际带进去的量）。点「总消耗」展开明细。
        -->
        <div v-if="sessionId" class="usage-meter">
          <button
            class="usage-chip"
            :class="{ active: showUsage }"
            title="本会话累计 token 消耗，点击查看明细"
            @click="showUsage = !showUsage"
          ><span class="usage-label">总消耗</span> {{ formatTokens(totalTokens(sessionUsage)) }}</button>

          <button
            class="usage-chip context-chip"
            title="当前上下文视图下的 token 估算（下一次发消息实际带进去的量）"
          ><span class="usage-label">上下文</span> {{ contextTokens === null ? '—' : formatTokens(contextTokens) }}</button>

          <div v-if="showUsage" class="usage-panel">
            <div class="usage-row usage-total">
              <span>合计</span>
              <b>{{ totalTokens(sessionUsage).toLocaleString() }}</b>
            </div>
            <!--
              四行是**并列**的，不能把「缓存命中」缩进到「输入」下面 ——
              实测确认二者互斥（input_tokens 不含缓存），缩进会读成「命中是输入的
              一部分」，那正是最容易算重的地方。
            -->
            <div class="usage-row">
              <span>输入（未命中缓存）</span>
              <b>{{ sessionUsage.input_tokens.toLocaleString() }}</b>
            </div>
            <div class="usage-row">
              <span>缓存命中</span>
              <b>{{ sessionUsage.cache_read_input_tokens.toLocaleString() }}</b>
            </div>
            <div v-if="sessionUsage.cache_creation_input_tokens > 0" class="usage-row">
              <span>缓存写入</span>
              <b>{{ sessionUsage.cache_creation_input_tokens.toLocaleString() }}</b>
            </div>
            <div class="usage-row">
              <span>输出</span>
              <b>{{ sessionUsage.output_tokens.toLocaleString() }}</b>
            </div>
            <div class="usage-note">四项相加即合计（输入与缓存命中互不重叠）</div>
          </div>
        </div>
      </div>

      <div class="messages-wrap">
        <!--
          消息目录：浮在消息区右侧，默认收成一条窄竖条，鼠标移入展开。
          放在 `messages-wrap` 里而不是 `.app-layout` 下 —— 它是浮动层，不该
          参与 flex 横向分配，否则小屏下会一直吃掉对话区的宽度。
        -->
        <MessageNav
          :messages="navMessages"
          :winFrom="winFrom"
          :totalTurns="totalTurns"
          :turnTokens="turnTokens"
          :turnIndex="turnIndex"
          :winSummarize="winSummarize"
          :onlyInContext="onlyInContext"
          :statuses="navStatuses"
          @scrollTo="scrollToMessage"
          @setWindows="handleSetWindows"
          @bulkAction="handleBulkAction"
          @toggleOnlyInContext="onlyInContext = !onlyInContext"
        />

        <!-- 本轮报错：错误事件在这里显形。以前只进 `run.error`，界面无一处读取。 -->
        <div v-if="runError" class="run-error">
          <span class="run-error__icon"><Icon name="warnFilled" :size="14" /></span>
          <span class="run-error__text">{{ runError }}</span>
          <el-button v-if="errorAction" link type="primary" @click="router.push(errorAction.to)">
            {{ errorAction.label }}
          </el-button>
        </div>
        <div class="messages" ref="messagesContainer" @scroll="onMessagesScroll">
        <div v-if="messages.length === 0" class="empty-hint">
          <p v-if="!sessionSopName">这个会话没有绑定 SOP，没有流程可走。</p>
          <p v-else>向「{{ sessionSopTitle || sessionSopName }}」发送消息</p>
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
            :roles="roles"
            :is-streaming="isStreaming"
            :all-tools="allTools"
            :trust-levels="trustLevels"
            :sop-modes="sopSpec?.modes"
            @approve="tid => handleApprove(tid, item.msg!.id)"
            @deny="(tid, reason) => denyTool(item.msg!.id, tid, reason)"
            @preview="block => openPreview(item.msg!, block)"
            @continue="continueTurn"
            @set-action="handleSetAction"
            @fork="handleFork"
          />
        </template>
      </div>
        <button
          v-if="showScrollBtn"
          class="scroll-to-bottom"
          title="回到底部"
          @click="scrollToBottom(true)"
        >↓</button>
      </div>

      <div class="input-area">
        <!--
          流程条：运行时头顶一行显示「进行中 + 当前节点」，后面紧跟下游卡片；
          否则只留两个入口（启动流程下拉 + 打开编辑器）。编辑器也能按 f 打开。
        -->
        <div v-if="sessionId" class="flow-bar">
          <!-- 编辑流程：挂在行首。它改的是当前 SOP 的图，跟这一行其余元素是同一次操作的对象 -->
          <button
            type="button"
            class="flow-edit"
            title="编辑当前 SOP 的流程（f）"
            @click="showFlowDialog = true"
          ><Icon name="edit" :size="12" /></button>
          <template v-if="flowState?.current_step">
            <span class="flow-status">
              <span class="flow-status-dot" />
              <span class="flow-status-label">当前节点</span>
              <span class="flow-status-node">{{ flowState.current_step.title || '未命名节点' }}</span>
            </span>
          </template>
          <!--
            流程停在「要用户补一句话」的节点上。这里必须给一句说明：
            此时没有卡片可点，不说清楚的话，界面上就是「什么都没有」。
          -->
          <span v-if="awaitingInput" class="flow-hint">在等你的输入，回车继续</span>
          <template v-if="flowChoices.length">
            <span class="flow-hint">流程待选：</span>
            <!--
              `key` 里带上 `choiceEpoch`：流程真的又走了一步就整批重建、动画重播。
              只比卡片内容不行 —— 走一圈回来停在同一节点时，内容是一模一样的。
              `animationDelay` 按下标错开，做成「逐个显现」。
            -->
            <button
              v-for="(c, i) in flowChoices"
              :key="`${choiceEpoch}-${c.target_step_id}`"
              :style="{ animationDelay: `${i * 60}ms` }"
              type="button"
              class="flow-choice"
              :class="`t-${c.type}`"
              @click="pickChoice(c, sessionId)"
            >{{ c.label || c.title }}</button>
          </template>
          <!--
            没有卡片时给出原因。否则「流程走到一半什么都没了」和「走完了」
            在界面上长得一模一样，只能靠猜。
          -->
          <span v-else-if="flowHint" class="flow-hint flow-hint-warn">{{ flowHint }}</span>
        </div>
        <!--
          录音时的波形条。只在 recording / transcribing 时出现 ——
          空闲时挂一条空白带只会让输入区凭空多一块高度。
        -->
        <div v-if="voice.phase.value !== 'idle'" class="voice-wave">
          <VoiceWave :levels="voice.levels.value" />
        </div>
        <InstructionPanel
          v-if="instruction.showing.value"
          :candidates="instruction.visible.value"
          :offset="instruction.offset.value"
          :highlight-row="instruction.highlightRow.value"
          @pick="i => { instruction.highlight.value = i; instruction.pick() }"
        />
        <!--
          输入框 + 语音按钮同一个定位盒：按钮绝对定位在框内右上角，
          这样它既「在输入框里面」，又不会跟着 textarea 自动长高跑位。
          textarea 右侧要留出按钮宽度，否则长文本会钻到按钮底下。
        -->
        <div class="input-box">
          <!--
            待发图片。上传在选完那一刻就开始了，这里显示的是「已经拿到
            asset_id、随时可发」的图 —— 上传中和已就绪分开画，避免用户以为
            点了发送图却没带上。
          -->
          <div v-if="pendingImages.length > 0 || uploadingImages > 0" class="pending-images">
            <div v-for="(p, i) in pendingImages" :key="p.assetId" class="pending-image">
              <img :src="p.previewUrl" :alt="`图片 ${i + 1}`" />
              <button
                type="button"
                class="pending-image__remove"
                title="移除"
                @click="removePendingImage(i)"
              >×</button>
            </div>
            <div v-for="n in uploadingImages" :key="`up-${n}`" class="pending-image pending-image--loading">
              <span class="pending-image__spin"><Icon name="refresh" :size="14" /></span>
            </div>
          </div>

          <textarea
            ref="inputEl"
            :value="inputText"
            @input="handleInput"
            @keydown="handleKeydown"
            @focus="instruction.focus()"
            @blur="instruction.blur()"
            @paste="onPaste"
            @dragover.prevent
            @drop="onDrop"
            :disabled="isStreaming"
            :placeholder="inputPlaceholder"
            rows="1"
          />

          <!--
            选图。当前模型不支持看图时置灰并说明原因 —— 让用户自己去猜
            「为什么点了没反应」是最差的一种。
          -->
          <label
            :class="['image-btn', { disabled: isStreaming || !currentModelVision }]"
            :title="
              !currentModelVision
                ? '当前模型不支持图片输入，请切换到带视觉能力的模型'
                : '添加图片（也可直接粘贴或拖入）'
            "
          >
            <Icon name="image" :size="15" />
            <input
              type="file"
              accept="image/*"
              multiple
              hidden
              :disabled="isStreaming || !currentModelVision"
              @change="onPickImages"
            />
          </label>

          <!--
            语音输入：点一下开始录，再点一下停止并转写。转出来的字填进输入框，
            **不自动发送** —— 同音错字要看一眼再发。
            transcribing 那一态禁用按钮：上传已经在跑，再点会让人以为没反应。
          -->
          <button
            :class="['voice-btn', voice.phase.value]"
            :disabled="isStreaming || voice.phase.value === 'transcribing'"
            :title="
              voice.phase.value === 'recording'
                ? '停止录音并转写'
                : voice.phase.value === 'transcribing'
                  ? '正在转写…'
                  : '语音输入'
            "
            @click="voice.toggle()"
          >
            <template v-if="voice.phase.value === 'recording'">
              <span class="voice-dot"></span>{{ voice.seconds.value }}s
            </template>
            <template v-else-if="voice.phase.value === 'transcribing'">
              <span class="voice-spin"><Icon name="refresh" :size="13" /></span>转写中
            </template>
            <template v-else><Icon name="mic" :size="15" /></template>
          </button>
        </div>

        <!--
          控件栏：左边管「这一轮怎么跑」（思考 / 信任度），右边是发送。
          全都贴着输入框，因为它们管的都是**即将发出的这一轮**。
        -->
        <div class="input-bar">
          <div class="input-opts">
            <label class="think-toggle" title="思考过程：是否让模型在回答前展开推理">
              <span class="think-label">思考</span>
              <input type="checkbox" v-model="showThinking" />
              <span class="toggle-slider"></span>
            </label>

            <!-- 提示音开关：回复结束 / 待审批各响一下。关掉只影响声音，不影响通知 -->
            <button
              type="button"
              class="sound-toggle"
              :class="{ off: !soundEnabled }"
              :title="soundEnabled ? '提示音：开（点击静音）' : '提示音：静音（点击打开）'"
              @click="setSoundEnabled(!soundEnabled)"
            ><Icon :name="soundEnabled ? 'sound' : 'mute'" :size="14" /></button>

            <!--
              工作模式：只换「元工具间接调用」的放行策略，不动 prompt、不动工具集。
              这里只显示**当前模式**，切换在下拉里选；点名字旁的编辑按钮就地改它。
            -->
            <div v-if="workModes.length > 0" class="mode-picker">
              <span class="think-label" title="工作模式：元工具间接调用工具时的放行策略"><Icon name="mode" :size="12" /> 模式</span>
              <span
                class="mode-name"
                :title="
                  currentMode
                    ? (modeId ? '本会话覆盖的模式' : '跟随 SOP 默认模式')
                    : '跟随 SOP 默认'
                "
              >
                {{ currentMode?.name ?? '跟随 SOP 默认' }}
              </span>
              <span
                v-if="!sopMetaTools"
                class="mode-off"
                title="这份 SOP 没开「元工具」，模型看不见 tool.invoke —— 换工作模式不会有任何效果。去 SOP 设置里打开元工具。"
              ><Icon name="warnFilled" :size="11" /> 切换不生效</span>
              <!--
                当前模式授权的工具里，有插件已经下线。具体是谁在模式编辑器里
                逐个标出 —— 这一行空间有限，只做「有事发生」的信号。
              -->
              <span v-if="offlineModeTools.length > 0" class="mode-offline">工具离线</span>
              <button
                v-if="currentModeId"
                type="button"
                class="mode-edit"
                title="编辑当前模式"
                @click="openModeEditor(currentModeId)"
              ><Icon name="edit" :size="12" /></button>
            </div>

            <!--
              信任度：本会话每轮「思考 + 回答」可用的 token 总量。
              档位表来自后端，所以 title 里的数字永远是真的。
            -->
            <div v-if="trustLevels.length > 0" class="trust-level">
              <span
                class="trust-label"
                title="信任度：决定本会话每轮可用于思考与回答的 token 总量。到顶时会明确停下，并给出「继续」。"
              ><Icon name="lock" :size="12" /> 信任度</span>
              <div class="trust-segs">
                <button
                  v-for="t in trustLevels"
                  :key="t.level"
                  :class="['trust-seg', { active: t.level === trustLevel }]"
                  :title="`${t.emoji} ${t.label}：思考 ${t.budget_tokens} / 输出 ${t.max_tokens} tokens`"
                  @click="changeTrustLevel(t.level)"
                >{{ t.emoji }}</button>
              </div>
              <span class="trust-name">{{ trustLabel(trustLevel) }}</span>
            </div>

            <!-- 模型也属于「这一轮怎么跑」，和思考 / 信任度并排 -->
            <ModelSelector
              v-if="providers.length > 0"
              :providers="providers"
              :modelId="selectedModelId"
              @update:modelId="selectedModelId = $event"
            />

            <!--
              工作目录：本机工具（读写文件、跑命令）的作用范围。
              没设的时候所有这类工具都不可用，所以它和模型一样摆在输入框这一行 ——
              要让「为什么读不了文件」一眼能自己找到答案。
            -->
            <WorkspacePicker v-model="workspaceRoot" :disabled="!sessionId" />
          </div>

          <div class="input-actions">
            <button
              @click="sendMessage"
              :disabled="isStreaming || uploadingImages > 0 || (!inputText.trim() && pendingImages.length === 0)"
              class="btn btn-primary"
            >发送</button>
            <button
              @click="inputText.trim() && saveAsInstruction(inputText.trim())"
              :disabled="isStreaming || !inputText.trim()"
              class="btn"
              title="发送并把这个内容存为指令（Ctrl+Enter）"
            >存指令</button>
            <button
              @click="startResume"
              :disabled="isStreaming || !sessionId"
              class="btn btn-accent"
              title="不新增消息，让模型接着往下说"
            >继续</button>
            <button v-if="isStreaming" @click="stopStreaming" class="btn btn-danger">停止</button>
          </div>
        </div>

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
    <!--
      用 el-dialog 而不是自己抽外壳：它自带遮罩、Esc（焦点在弹窗内时）、
      点遮罩关闭，且走 useModal 的 modal 作用域。这里只需要负责「打开 / 关闭」
      和内容 —— 内容就是 SessionPanel，它不再有自己的侧栏样式。
    -->
    <ElDialog
      v-model="showSessions"
      width="min(560px, 92vw)"
      top="8vh"
      append-to-body
      class="session-dialog"
    >
      <!-- 新建按钮放标题栏：它是这个弹窗的主操作，占列表第一行只会白吃一条高度 -->
      <template #header="{ titleId, titleClass }">
        <div class="session-dialog__head">
          <span :id="titleId" :class="titleClass">会话</span>
          <button class="btn btn-primary" @click="showSessions = false; handleNewSession()">＋ 新建</button>
        </div>
      </template>

      <SessionPanel
        ref="sessionPanelRef"
        :currentSessionId="sessionId"
        @select="sid => { showSessions = false; void handleSelectSession(sid) }"
        @deleted="handleSessionDeleted"
      />
    </ElDialog>

    <!-- ═══ SOP 设置（顶部「角色设置」进来）═══ -->
    <RoleSettingsDialog
      v-model="showRoleEditor"
      :sopName="sessionSopName"
      :allTools="allTools"
      :providers="providers"
      @saved="refreshRolesAndRole"
      @refreshTools="refreshTools"
    />

    <!-- ═══ 新建 SOP（创建会话面板的「＋ 新建」）═══ -->
    <RoleSettingsDialog
      v-model="showCreateRole"
      mode="create"
      :sopName="null"
      :allTools="allTools"
      :providers="providers"
      @saved="handleRoleCreated"
      @refreshTools="refreshTools"
    />

    <!-- ═══ 编辑 SOP（创建会话面板卡片的「编辑」）═══ -->
    <RoleSettingsDialog
      v-model="showEditSop"
      mode="edit"
      :sopName="editTargetSop"
      :allTools="allTools"
      :providers="providers"
      @saved="refreshRolesAndRole"
      @refreshTools="refreshTools"
    />

    <!-- ═══ Plugin Modal ═══ -->
    <PluginModal
      v-model:visible="showPluginModal"
      :sessionId="sessionId"
      :plugins="plugins"
      :pluginsLoading="pluginsLoading"
      :bindings="sessionBindings"
      @refresh="refreshPlugins"
      @update:bindings="sessionBindings = $event"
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
      v-if="editingModeId && sessionSopName"
      v-model="showModeEditor"
      :mode-id="editingModeId"
      :mode="editingMode"
      :sop-name="sessionSopName"
      :all-tools="allTools"
      :policies="sopSpec?.policies ?? {}"
      @saved="loadWorkModes"
    />

    <!-- ═══ 流程编排弹窗（f） ═══ -->
    <FlowDialog
      v-model="showFlowDialog"
      :sop-name="sessionSopName"
      :current-step-id="flowState?.current_step?.id ?? null"
      :session-defaults="{
        thinking: showThinking,
        model_id: selectedModelId || null,
        trust_level: trustLevel,
      }"
      :providers="providers"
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

/* ── 会话列表弹窗 ────────────────────────────────────────────── */

.session-dialog__head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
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

/* ── token 消耗 ─────────────────────────────────────────────────────────── */

/* 面板相对它定位，所以量器本身是定位上下文。
   两段读数并排成一个块：中间只留一条分隔，不再各自占一个 `.usage-meter` */
.usage-meter {
  position: relative;
  flex-shrink: 0;
  display: inline-flex;
  align-items: stretch;
  border: 1px solid var(--ds-border);
  border-radius: var(--ds-r-sm);
  background: var(--ds-surface-2);
  overflow: visible;
}

/* 前置文字（「总消耗」「上下文」）：比数字淡一档，避免和数字抢注意力 */
.usage-label {
  color: var(--ds-text-soft);
  font-family: var(--ds-font-sans, inherit);
  font-weight: 400;
}

.usage-chip {
  font-size: 0.8rem;
  color: var(--ds-text);
  background: transparent;
  border: none;
  padding: 4px 11px;
  border-radius: 0;
  font-family: var(--ds-font-mono);
  cursor: pointer;
  white-space: nowrap;
  transition: background 0.15s;
}

/* 两段读数之间一条竖向分隔线，拼成同一个块 */
.usage-chip + .usage-chip {
  border-left: 1px solid var(--ds-border);
}

.usage-chip:hover,
.usage-chip.active {
  background: var(--ds-surface-3);
}

.usage-chip:first-child { border-radius: var(--ds-r-sm) 0 0 var(--ds-r-sm); }
.usage-chip:last-child { border-radius: 0 var(--ds-r-sm) var(--ds-r-sm) 0; }

/* 上下文 token 估算用不同配色，和累计消耗区分开 */
.context-chip {
  color: var(--ds-primary);
  background: var(--ds-primary-bg);
}

.context-chip:hover,
.context-chip.active {
  background: var(--ds-primary-bg);
}

.usage-panel {
  position: absolute;
  top: calc(100% + 6px);
  left: 0;
  z-index: 20;
  /* 够宽，底下的说明才不会把「重叠）」甩到单独一行变成孤字 */
  min-width: 264px;
  padding: 10px 12px;
  background: var(--ds-surface);
  border: 1px solid var(--ds-border);
  border-radius: var(--ds-r-md);
  box-shadow: var(--ds-shadow-pop);
  font-size: 0.78rem;
  color: var(--ds-text);
}

.usage-row {
  display: flex;
  align-items: baseline;
  justify-content: space-between;
  gap: 16px;
  padding: 2px 0;
}

.usage-row b {
  font-family: var(--ds-font-mono);
  font-weight: 600;
}

.usage-total {
  padding-bottom: 6px;
  margin-bottom: 6px;
  border-bottom: 1px solid var(--ds-border);
  color: var(--ds-text-strong);
}

.usage-total b {
  font-size: 0.92rem;
}

.usage-note {
  margin-top: 8px;
  padding-top: 6px;
  border-top: 1px solid var(--ds-border);
  font-size: 0.68rem;
  color: var(--ds-text-dim);
  line-height: 1.4;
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
.flow-status {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  padding: 3px 8px;
  border: 1px solid var(--ds-border);
  border-radius: var(--ds-r-sm);
  background: var(--ds-surface-2);
}
.flow-status-dot {
  width: 7px;
  height: 7px;
  border-radius: 50%;
  background: var(--ds-primary, #4f8cff);
  animation: flow-status-pulse 1.2s ease-in-out infinite;
}
@keyframes flow-status-pulse {
  0%, 100% { opacity: 1; transform: scale(1); }
  50% { opacity: 0.35; transform: scale(0.8); }
}
.flow-status-label {
  color: var(--ds-text-dim);
}
.flow-status-node {
  font-weight: 600;
  color: var(--ds-primary, #4f8cff);
}
.flow-bar {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 6px;
  margin-bottom: 8px;
  font-size: 12px;
}
.flow-hint {
  color: var(--ds-text-dim);
}
/* 没有出口卡片时的原因说明：要显眼，否则用户以为是卡死了 */
.flow-hint-warn {
  color: var(--ds-warning);
  font-size: 11px;
  max-width: 420px;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.flow-choice {
  padding: 4px 10px;
  border: 1px solid var(--ds-border);
  border-left: 3px solid var(--ds-primary, #4f8cff);
  border-radius: var(--ds-r-sm);
  background: var(--ds-surface);
  color: inherit;
  font-size: 12px;
  cursor: pointer;
  /* 每次「新一次待选」都重播（见 useFlowEditor 的 choiceEpoch） */
  animation: flow-choice-in 240ms ease-out both;
}

/*
 * 待选进场。`both` 不能省：animation-delay 那段时间要保持在 `from` 的透明态，
 * 否则整排会先出现、再消失、再淡入 —— 闪一下比不动还难看。
 */
@keyframes flow-choice-in {
  from { opacity: 0; transform: translateX(-6px); }
  to   { opacity: 1; transform: none; }
}

/* 关掉动效的用户不要这批动画 */
@media (prefers-reduced-motion: reduce) {
  .flow-choice { animation: none; }
}
.flow-choice:hover {
  background: color-mix(in srgb, var(--ds-primary, #4f8cff) 10%, var(--ds-surface));
}
.flow-choice.t-switch_mode {
  border-left-color: var(--ds-accent);
}
/* 场景节点：和「切模式」的紫区分开 —— 两件事现在分开了，颜色也该分开 */
.flow-choice.t-scene {
  border-left-color: #12897F;
}
.flow-choice.t-send_command {
  border-left-color: var(--ds-success);
}
.flow-choice.t-prune {
  border-left-color: var(--ds-danger);
}
.flow-picker {
  padding: 4px 8px;
  border: 1px solid var(--ds-border);
  border-radius: var(--ds-r-sm);
  background: var(--ds-surface);
  color: var(--ds-text-dim);
  font-size: 12px;
  cursor: pointer;
}
/* 编辑流程：钉在行首的小方块图标。和 `.flow-status` 同高，不额外撑行 */
.flow-edit {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  width: 22px;
  height: 22px;
  padding: 0;
  border: 1px solid var(--ds-border);
  border-radius: var(--ds-r-sm);
  background: transparent;
  color: var(--ds-text-dim);
  cursor: pointer;
  flex-shrink: 0;
}
.flow-edit:hover {
  color: var(--ds-primary, #4f8cff);
  border-color: var(--ds-primary, #4f8cff);
}

.input-area {
  padding: 12px 16px;
  border-top: 1px solid var(--ds-border);
  flex-shrink: 0;
  position: relative;
}

/* 控件栏：左控件组 / 右发送，`margin-left: auto` 把发送顶到最右 */
.input-bar {
  display: flex;
  align-items: center;
  gap: 12px;
  margin-top: 8px;
}

.input-opts {
  display: flex;
  align-items: center;
  gap: 14px;
  flex-wrap: wrap;
  min-width: 0;
}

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

/* 输入框的定位盒：语音按钮绝对定位在它内部右上角 */
.input-box {
  position: relative;
}

/* ── 待发图片 ─────────────────────────────────────────────────────────────
   贴在 textarea 上方，横向排列。图本身就是最好的说明，不再加文件名之类
   的信息 —— 用户只关心「要发的是不是这几张」。 */
.pending-images {
  display: flex;
  flex-wrap: wrap;
  gap: 8px;
  margin-bottom: 8px;
}

.pending-image {
  position: relative;
  width: 64px;
  height: 64px;
  border-radius: var(--ds-r-sm);
  overflow: hidden;
  border: 1px solid var(--ds-border-strong);
  background: var(--ds-surface-2);
  flex-shrink: 0;
}

.pending-image img {
  width: 100%;
  height: 100%;
  object-fit: cover;
  display: block;
}

.pending-image__remove {
  position: absolute;
  top: 2px;
  right: 2px;
  width: 18px;
  height: 18px;
  display: flex;
  align-items: center;
  justify-content: center;
  border: none;
  border-radius: 50%;
  background: rgba(0, 0, 0, .55);
  color: #fff;
  font-size: 13px;
  line-height: 1;
  cursor: pointer;
  padding: 0;
  opacity: 0;
  transition: opacity .15s;
}

.pending-image:hover .pending-image__remove { opacity: 1; }

.pending-image--loading {
  display: flex;
  align-items: center;
  justify-content: center;
  color: var(--ds-text-dim);
}

.pending-image__spin {
  animation: img-spin 1s linear infinite;
}

@keyframes img-spin { to { transform: rotate(360deg); } }

/* 选图按钮：和语音按钮同为框内小按钮，位置在左下，避免和右上角的语音挤 */
.image-btn {
  position: absolute;
  left: 8px;
  bottom: 8px;
  width: 26px;
  height: 26px;
  display: flex;
  align-items: center;
  justify-content: center;
  border-radius: var(--ds-r-sm);
  color: var(--ds-text-soft);
  cursor: pointer;
  transition: background .2s, color .2s;
  z-index: 1;
}

.image-btn:hover { background: var(--ds-surface-2); color: var(--ds-text-strong); }

.image-btn.disabled { opacity: .4; cursor: not-allowed; }

.input-area textarea {
  display: block;
  width: 100%;
  /* 右侧给语音按钮、左侧给选图按钮让位，否则长文本会钻到按钮底下 */
  padding: 10px 48px 10px 42px;
  background: var(--ds-input-bg);
  color: var(--ds-text-strong);
  border: 1px solid var(--ds-border-strong);
  border-radius: var(--ds-r-md);
  font-size: 0.95rem;
  font-family: inherit;
  /* 行高显式写定：autoGrow 要拿它算 8 行封顶高度，不能被字体差异影响 */
  line-height: 1.5;
  resize: none;
  overflow-y: hidden;
  outline: none;
  box-sizing: border-box;
  transition: border-color .2s, box-shadow .25s, background .2s;
}

.input-area textarea::placeholder { color: var(--ds-text-dim); }

.input-area textarea:hover { border-color: var(--ds-border-strong); }

.input-area textarea:focus {
  background: var(--ds-input-bg-focus);
  border-color: var(--ds-primary-border);
  box-shadow: 0 0 0 3px var(--ds-focus-ring), 0 0 22px var(--ds-primary-glow-soft);
}

.input-area textarea:disabled { background: var(--ds-surface); }

/* 输入框禁用时按钮底色跟着变，否则框里会出现一块颜色不对的补丁 */
.input-area textarea:disabled ~ .voice-btn { background: var(--ds-surface); }

.think-toggle {
  display: flex;
  align-items: center;
  gap: 6px;
  cursor: pointer;
  flex-shrink: 0;
}

.think-toggle input {
  opacity: 0;
  width: 0;
  height: 0;
  position: absolute;
}

.think-toggle .toggle-slider {
  position: relative;
  width: 34px;
  height: 20px;
  background: var(--ds-border-strong);
  border-radius: var(--ds-r-md);
  transition: 0.2s;
  flex-shrink: 0;
}

.think-toggle .toggle-slider::before {
  content: '';
  position: absolute;
  height: 16px;
  width: 16px;
  left: 2px;
  bottom: 2px;
  background: var(--ds-surface);
  border-radius: 50%;
  transition: 0.2s;
}

.think-toggle input:checked + .toggle-slider {
  background: var(--ds-accent);
}

.think-toggle input:checked + .toggle-slider::before {
  transform: translateX(14px);
}

.think-label {
  font-size: 0.8rem;
  color: var(--ds-text-soft);
  white-space: nowrap;
  line-height: 1;
}

/* ── 信任度控件 ─────────────────────────────────────────────────────────── */

.trust-level {
  display: flex;
  align-items: center;
  gap: 6px;
  flex-shrink: 0;
}

.trust-label {
  font-size: 0.8rem;
  color: var(--ds-text-soft);
  white-space: nowrap;
  cursor: help;
}

/* ── 当前工作模式（只读展示，切换/编辑在别处） ────────────────────── */

.mode-picker {
  display: flex;
  align-items: center;
  gap: 6px;
  flex-shrink: 0;
  min-width: 0;
  padding: 3px 6px 3px 8px;
  border-radius: var(--ds-r-md);
  border: 1px solid var(--ds-border);
  background: var(--ds-surface);
}

.mode-name {
  font-size: 0.8rem;
  color: var(--ds-text);
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
  max-width: 160px;
  line-height: 1;
}

.mode-off {
  font-size: 0.7rem;
  color: var(--ds-warn, #c98a1b);
  white-space: nowrap;
  line-height: 1;
}

/* 离线工具提示：和 `.mode-off` 同一行同一号字，`cursor: help` 提示可以悬停看详情 */
.mode-offline {
  font-size: 0.7rem;
  color: var(--ds-warn, #c98a1b);
  white-space: nowrap;
  line-height: 1;
  cursor: help;
}

.mode-edit {
  border: none;
  background: transparent;
  cursor: pointer;
  padding: 2px 4px;
  border-radius: var(--ds-r-sm);
  font-size: 0.78rem;
  line-height: 1;
  opacity: 0.6;
  transition: opacity 0.15s, background 0.15s;
}

.mode-edit:hover {
  opacity: 1;
  background: var(--ds-surface);
}

.trust-segs {
  display: flex;
  gap: 2px;
  background: var(--ds-surface-2);
  border-radius: var(--ds-r-md);
  padding: 2px;
}

.trust-seg {
  border: none;
  background: transparent;
  cursor: pointer;
  padding: 2px 5px;
  border-radius: var(--ds-r-sm);
  font-size: 0.9rem;
  line-height: 1;
  /* 未选中的档位压成灰的：一排彩色 emoji 全亮着会看不出当前是第几档 */
  filter: grayscale(1);
  opacity: 0.5;
  transition: 0.15s;
}

.trust-seg:hover { opacity: 0.8; }

.trust-seg.active {
  background: var(--ds-accent);
  filter: none;
  opacity: 1;
}

.trust-name {
  font-size: 0.75rem;
  color: var(--ds-accent);
  min-width: 2.5em;
}

/* 录音波形条：贴在输入框上方，高度固定，不让它撑动下面的布局 */
.voice-wave {
  height: 36px;
  margin-bottom: 6px;
  padding: 0 2px;
  box-sizing: border-box;
}

/* 语音输入按钮。三态靠 class 区分：默认话筒图标、recording 红点+秒数、transcribing 转圈。
   它钉在输入框内部右上角，所以背景要跟输入框一致，不能透明（否则压字）。
   recording 态会变宽，`right` 固定 → 自动向左伸展。 */
.voice-btn {
  position: absolute;
  top: 7px;
  right: 8px;
  z-index: 1;
  display: inline-flex;
  align-items: center;
  gap: 4px;
  height: 24px;
  padding: 0 6px;
  border: 1px solid var(--ds-border);
  border-radius: var(--ds-r-md);
  background: var(--ds-input-bg);
  color: var(--ds-text-soft);
  font-size: 0.8rem;
  cursor: pointer;
  transition: 0.15s;
  white-space: nowrap;
}

.voice-btn:hover:not(:disabled) {
  border-color: var(--ds-border-strong);
  color: var(--ds-text);
}

.voice-btn:disabled { opacity: 0.45; cursor: not-allowed; }

/* 提示音开关：和旁边那些小按钮同尺寸，关掉时变灰 */
.sound-toggle {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  width: 24px;
  height: 24px;
  padding: 0;
  border: 1px solid var(--ds-border);
  border-radius: var(--ds-r-md);
  background: transparent;
  color: var(--ds-text-soft);
  cursor: pointer;
  transition: 0.15s;
}

.sound-toggle:hover {
  border-color: var(--ds-border-strong);
  color: var(--ds-text);
}

.sound-toggle.off {
  opacity: 0.45;
}

/* 录音中：红色边框 + 一个呼吸的红点，比静止的红更「它正在录」 */
.voice-btn.recording {
  border-color: var(--ds-danger);
  color: var(--ds-danger);
}

.voice-dot {
  width: 7px;
  height: 7px;
  border-radius: 50%;
  background: var(--ds-danger);
  animation: voice-pulse 1s ease-in-out infinite;
}

@keyframes voice-pulse {
  0%, 100% { opacity: 1; }
  50% { opacity: 0.25; }
}

/* 转写中：转个圈，让「在等」这件事看得见 */
.voice-spin {
  display: inline-block;
  animation: voice-rotate 1.2s linear infinite;
}

@keyframes voice-rotate {
  to { transform: rotate(360deg); }
}

.input-actions {
  display: flex;
  gap: 8px;
  margin-left: auto;
  flex-shrink: 0;
}

</style>
