<script setup lang="ts">
import {computed, onActivated, onBeforeUnmount, onDeactivated, onMounted, provide, ref, watch,  } from 'vue'

// KeepAlive 靠组件 name 匹配（App.vue 里 `<KeepAlive include="ChatView">`）。
defineOptions({ name: 'ChatView' })
import {useRoute, useRouter} from 'vue-router'
import {
  fetchProviders,
  fetchTools,
  fetchTrustLevels,
  fetchUsableSops,
  type Message,
  type SopItem,
} from '@/api/chat'
import { toUiMessages } from '@/utils/messageShape'
import { Connection, Cpu, Folder, Setting, WarnTriangleFilled } from '@element-plus/icons-vue'
import { useFlowStore } from '@/stores/flow'
import { useChatSession } from '@/stores/session'
import { useSopManager } from '@/stores/sopManager'
import { startAgentLink, stopAgentLink } from '@/composables/agentLink'
import { usePlugins } from '@/composables/usePlugins'
import { useToolApproval } from '@/composables/useToolApproval'
import { useCommands, cmd } from '@/composables/useCommands'
import SessionDialog from '@/components/SessionDialog.vue'
import CreateSessionPanel from '@/components/CreateSessionPanel.vue'
import PluginModal from '@/components/PluginModal.vue'
import MessageNav from '@/components/MessageNav.vue'
import MessageItem from '@/components/MessageItem.vue'
import BranchSwitcher from '@/components/BranchSwitcher.vue'
import UsageMeter from '@/components/UsageMeter.vue'
import WorkspacePicker from '@/components/WorkspacePicker.vue'
import ToolPreviewModal from '@/components/ToolPreviewModal.vue'
import ControlPanel from '@/components/input/ControlPanel.vue'
import {useChatScroll} from '@/composables/useChatScroll'
import {preloadSounds, setSoundEnabled, soundEnabled} from '@/utils/sound'

// ── Shared state ────────────────────────────────────────────────────────────

/** 当前会话是否在跑：从 chatSessions 推导，多会话并行时不能用一个全局布尔。 */
const isStreaming = computed<boolean>(() => session.isStreaming)

const messagesContainer = ref<HTMLElement | null>(null)

/** 输入区组件引用：清空、审批后补流、消息卡片上的「继续」。 */
const inputArea = ref<{
  clear: () => void
  resume: () => void
  stop: () => void
  continueTurn: () => void
} | null>(null)

// ── 实时事件：建连与帧转发都在 agentLink.ts（连接级，不进会话 store），这里只启停 ──
/** 会话 store（`session.init(deps)` 在下面，等 scroll / flow 都建好之后调）。 */
const session = useChatSession()
/** 多会话运行时表（谁在跑、谁在等审批）—— 归 store。 */
const chatSessions = session.chatSessions
const sopManager = useSopManager()

startAgentLink()

// 提示音文件先拉一遍，第一次响才不会延迟
preloadSounds()

// ── 滚动位置：吸底与锚点的互斥规则在 useChatScroll 里 ──
const scroll = useChatScroll(messagesContainer)

/** 当前视口顶部的那条消息 id：右侧导航据此高亮 + 加粗横条。 */
const activeMessageId = ref<string>('')

let activeRaf = 0
/** 量「当前看到哪条」：第一条下沿越过容器顶部的就是。滚动时每帧最多算一次。 */
function measureActiveMessage(): void {
  cancelAnimationFrame(activeRaf)
  activeRaf = requestAnimationFrame(() => {
    const el = messagesContainer.value
    if (!el) { activeMessageId.value = ''; return }
    const top = el.getBoundingClientRect().top
    for (const node of el.querySelectorAll<HTMLElement>('[data-message-id]')) {
      if (node.getBoundingClientRect().bottom > top + 1) {
        activeMessageId.value = node.dataset.messageId ?? ''
        return
      }
    }
    activeMessageId.value = ''
  })
}

/** 消息滚动 = 先走 scroll.onScroll（吸底），再更新当前可见条。 */
function onMessagesScroll(): void {
  scroll.onScroll()
  measureActiveMessage()
}

/** 可选 SOP 列表（只收 ok===true 的，加载失败的建不出来）。 */
const sops = ref<SopItem[]>([])

const showPluginModal = ref(false)

/** 会话列表弹窗（快捷键 s）：原先是常驻左栏，小屏太吃宽度。 */
const showSessions = ref(false)

// ── 上下文窗口 / 分支 / 轮表 / 用量：全在 stores/session.ts，换会话整份替换 ──

/** 只显示会进上下文的消息（主列表 + 右侧目录都过滤）。初值从 URL 的 `?view=context` 读。 */
const onlyInContext = ref(useRoute().query.view === 'context')

/** 目录里是否显示用户轮（关了只显示场景行）。初值从 URL 的 `?nav=users` 读。 */
const showUserMessages = ref(useRoute().query.nav === 'users')

/** 切「仅场景 / 用户消息」：状态走 URL，刷新不丢。 */
function setShowUserMessages(v: boolean): void {
  showUserMessages.value = v
  syncUrl()
}

/** 一条列表项。上下文视图现在也是完整 Message，所以只有一种形态。 */
type DisplayItem = { key: string; msg: Message }

/** 主列表条目：默认原消息，「只看未排除」时用后端上下文视图（与喂模型同一份 render_messages）。 */
const displayItems = computed<DisplayItem[]>(() => {
  if (!onlyInContext.value) {
    // 用 visibleMessages：正在生成的那条还没落库，只存在于 RunState。
    return session.visibleMessages.map(m => ({ key: m.id, msg: m }))
  }
  const items: DisplayItem[] = toUiMessages(session.contextMessages, session.allTools)
    .map(m => ({ key: m.id, msg: m }))
  // 流式消息还没落库，`session.contextMessages` 里没有它，单独补到末尾
  for (const m of session.streamingMessages) items.push({ key: m.id, msg: m })
  return items
})


session.init({
  markAction: (messageId, action) => {
    const m = session.messages.find(x => x.id === messageId)
    if (m) m.action = action
  },
  captureAnchor: scroll.captureAnchor,
  restoreScroll: () => { scroll.restoreScroll(); measureActiveMessage() },
  scrollToBottom: scroll.scrollToBottom,
  refetchPreviews: () => refetchPreviews(),
  onFlowChanged: sid => { void flow.refreshFlowState(sid); void session.syncLiveMode(sid) },
  submitFlowInput: text => flow.submitInput(text, session.id),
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
  sessionId: () => session.id,
  messages: () => session.messages,
  visibleMessages: () => session.visibleMessages,
  sessions: chatSessions,
  resume: () => inputArea.value?.resume(),
})
/** 流式增长不触发滚动，盯 displayItems 保吸底（不传 force，翻历史时不抢）。 */
watch(
  () => displayItems.value.length,
  () => scroll.scrollToBottom(),
)
// 流式那条的高度是在同一条消息里长出来的，长度不变但内容变了，得单独盯一次
watch(
  () => session.streamingMessages.map(m => m.content.length).join(','),
  () => scroll.scrollToBottom()
)
// `session.id` 等会话状态由 `useChatSession` 提供（见下方），这里不再自己声明。

// ── Plugins：状态与拉取在 usePlugins.ts，写请求由 PluginModal 自己发（它拿得到失败详情） ──
const pluginsCtl = usePlugins({
  sessionId: () => session.id,
  isOpen: () => showPluginModal.value,
})

// ── Composable ──────────────────────────────────────────────────────────────

// ── Data loading ────────────────────────────────────────────────────────────

async function loadToolsAndProviders(): Promise<void> {
  // 各拉各的，别放同一个 Promise.all：一起失败会让工具全判离线、模型选不了。
  const [tools, provs] = await Promise.all([
    fetchTools().catch(e => {
      console.error('Failed to load tools:', e)
      return session.allTools
    }),
    fetchProviders().catch(e => {
      console.error('Failed to load providers:', e)
      return session.providers
    }),
  ])
  session.allTools = tools
  session.providers = provs
  // 设置默认模型
  const firstModel = provs[0]?.models[0]
  if (firstModel && !session.selectedModelId) session.selectedModelId = firstModel.id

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

/** 拉档位表：失败就留空表，对话不受影响（后端仍用默认档）。 */
async function loadTrustLevels(): Promise<void> {
  try {
    const { default_level, levels } = await fetchTrustLevels()
    session.trustLevels = levels
    session.trustLevel = default_level
  } catch (e) {
    console.error('Failed to fetch trust levels:', e)
  }
}

// ── URL 同步：「现在在哪」写进 query，刷新能原样回来（角色已由 SOP 取代） ──

const route = useRoute()
const router = useRouter()

/** URL 里的单值 query。重复参数 / 缺省一律当没有 —— 不当数组解。 */
function queryValue(name: string): string {
  const v = route.query[name]
  return typeof v === 'string' ? v : ''
}

function syncUrl(): void {
  if (session.isRestoring()) return

  const next: Record<string, string> = {}
  if (session.id) next.session = session.id
  if (onlyInContext.value) next.view = 'context'
  if (showUserMessages.value) next.nav = 'users'

  // 没变就别动 history。否则每个 watch 触发都是一次真实的导航。
  const same = Object.entries(next).every(([k, v]) => queryValue(k) === v)
    && Object.keys(route.query).every(k => k in next)
  if (same) return
  // replace 而非 push：换会话不该在后退历史里堆一长串。
  router.replace({ query: next }).catch(e => console.error('Failed to sync URL:', e))
}

/** 切「渲染视图 / 全部」：状态走 URL，刷新不丢。 */
function setOnlyInContext(v: boolean): void {
  onlyInContext.value = v
  syncUrl()
}

/** 从 URL 恢复会话（绑定的 SOP 由 session.sop_name 决定，URL 不记角色）。 */
async function restoreFromUrl(): Promise<void> {
  session.setRestoring(true)
  try {
    const sid = queryValue('session')
    if (sid && !(await session.select(sid))) {
      // 会话被删了 / id 是脏的：留在 URL 里会每次刷新都白失败一次
      session.id = null
    }
  } finally {
    // 收尾这一次是**权威的**：无论上面成功与否，都把 URL 对齐到真实状态
    session.setRestoring(false)
    syncUrl()
  }
}

onMounted(async () => {
  await loadToolsAndProviders()
  // loadWorkModes 不在这里调：此刻 sessionSopName 还是 null，由下面的 watch 驱动。
  await restoreFromUrl()
})

/**
 * 被 KeepAlive 保留后，切回来时 `onMounted` 不会再跑。
 *
 * 但 URL 可能已经变了（别处点了个会话链接跳回来），所以要按 URL 再对齐一次。
 * 只有 URL 里的 session 和当前不同才动作 —— 否则每次切回来都重拉一遍，
 * 白闪一下。
 */
onActivated(async () => {
  const sid = queryValue('session')
  if (sid && sid !== session.id) await restoreFromUrl()
})

// ── 会话级开关：改完立刻 PATCH ──

// 会话 id 变了就同步 URL —— 同上，必须在解构出 `session.id` 之后再 watch。
watch(() => session.id, syncUrl)

// 每轮结束（含出错/停止）重拉上下文估算，否则 chip 停在旧值。
watch(isStreaming, streaming => {
  if (!streaming) void session.refreshContextTokens()
})

/** 顶部「角色配置」：打开 SOP 管理弹窗，直接落到当前 SOP 的当前运行场景。 */
async function openRoleEditor(): Promise<void> {
  // 弹窗打开的是「正在跑的」场景，以最新运行态为准，别用可能过期的 flowState。
  const sid = session.id
  if (sid) await flow.refreshFlowState(sid)
  // 栈顶才是当前场景；scene 字段可能被同名场景盖平，用栈尾更准。
  const stack = flow.flowState?.scene_stack ?? []
  sopManager.open({
    sop: session.sopName,
    tab: 'scenes',
    scene: stack[stack.length - 1] ?? '',
  })
}

/** 创建会话面板上的「＋ 新建 SOP」：打开 SOP 管理弹窗。 */
function openCreateRole(): void {
  sopManager.open()
}

/** 卡片上的「编辑」：打开 SOP 管理弹窗并选中该 SOP。 */
function openEditSop(sopName: string): void {
  sopManager.open({ sop: sopName, tab: 'sop' })
}

/** 新建会话：清掉当前会话相关的一切，回到创建面板。 */
function handleNewSession(): void {
  session.reset()
  inputArea.value?.clear()
}

/** 删掉的正好是当前会话 → 界面回到创建面板。 */
function handleSessionDeleted(sid: string): void {
  if (sid === session.id) handleNewSession()
}



// ── Helpers ─────────────────────────────────────────────────────────────────

/** 流程：弹窗与运行态都在 flow store 里，这里只把依赖接上。 */
const flow = useFlowStore()
flow.init({
  sessionId: () => session.id,
  syncLiveMode: sid => { void session.syncLiveMode(sid) },
})

/** 全局快捷键：判定规则在 useCommands 里，裸字母只在非输入框时生效。 */
const { register: registerCommands, holdScope, available: availableCommands } = useCommands()

/**
 * 本页是否「当前在台上」。KeepAlive 保留了组件，`onScopeDispose` 不会触发，
 * 注册的命令（`s` / `y` / `n` …）不判这一条就会在别的页面里照样响应。
 */
const activated = ref(true)
onActivated(() => {
  activated.value = true
  flow.pageActive = true
})
onDeactivated(() => {
  activated.value = false
  flow.pageActive = false
})

registerCommands(
  cmd('chat.approve', ['y'], 'chat', '批准这次工具调用')(
    () => activated.value && firstPending.value !== null,
    () => {
      const pending = firstPending.value
      if (pending) handleApprove(pending.toolId, pending.messageId)
    },
  ),
  cmd('chat.deny', ['n'], 'chat', '拒绝这次工具调用')(
    () => activated.value && firstPending.value !== null,
    () => {
      const pending = firstPending.value
      if (pending) denyTool(pending.messageId, pending.toolId)
    },
  ),
  cmd('chat.sessions', ['s'], 'chat', '会话列表')(() => activated.value, () => {
    showSessions.value = true
  }),
  {
    // 弹窗里的输入框（拒绝理由、面板搜索框）也要能 Esc 关掉
    ...cmd('modal.escape', ['Escape'], 'modal', '关闭弹窗')(() => true, () => {
      // 谁开着就关谁（预览 → 会话列表），预览内部的层级由组件自己判。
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

/** 弹窗开着要占 modal 作用域，否则按 y 会批准背后那张审批卡（el-dialog 的 useModal 与 useCommands 各管各的）。 */
let releaseModalScope: (() => void) | null = null
watch(
  () => !!(showPluginModal.value || showSessions.value),
  open => {
    if (open && !releaseModalScope) releaseModalScope = holdScope('modal')
    else if (!open && releaseModalScope) {
      releaseModalScope()
      releaseModalScope = null
    }
  },
)

onBeforeUnmount(() => {
  // 关连接退订阅：否则组件销毁后事件还会投给失效闭包（flow_state 在 flow store 里）。
  stopAgentLink()
})

// ── 控件栏上下文（`ControlBar` 注入）─────────────────────────────────────
const CONTROL_BAR_KEY = 'control-bar'

provide(
  CONTROL_BAR_KEY,
  computed(() => ({
    soundEnabled: soundEnabled.value,

    toggleSound: () => { setSoundEnabled(!soundEnabled.value) },
  })),
)

</script>

<template>
  <div class="app-layout">
    <!-- ═══ CENTER ═══ -->
    <!-- 还没建会话：满屏创建面板，传 sops 而非 roles（建会话认 sop_name）。 -->
    <CreateSessionPanel
      v-if="!session.id"
      :sops="sops"
      :creating="session.creating"
      @create="session.create"
      @createSop="openCreateRole"
      @editSop="openEditSop"
      @openSessions="showSessions = true"
      @deleted="refreshSops"
    />

    <main v-else class="chat-view">
      <div class="chat-header">
        <el-button link size="small" :icon="Cpu" title="编辑当前角色的提示词与工具" @click="openRoleEditor">
          {{ session.sopTitle || session.sopName || '未绑定 SOP' }}
        </el-button>
        <!-- 会话列表入口：没有按钮的话用户只能靠快捷键 `s` 摸到它 -->
        <el-button link size="small" title="切换会话（快捷键 s）" @click="showSessions = true">会话</el-button>

        <BranchSwitcher
          v-if="session.id"
          :activeBranchId="session.activeBranchId"
          :branches="session.branches"
          :branchLabels="session.branchLabels"
          @switch="session.switchBranch"
        />

        <UsageMeter
          v-if="session.id"
          :usage="session.usage"
          :contextTokens="session.contextTokens"
        />

        <!-- 会话级设置：工作目录、插件（都依赖当前会话） -->
        <el-popover placement="bottom-end" trigger="click" :width="260">
          <template #reference>
            <el-button link size="small" title="会话设置" :icon="Setting" />
          </template>
          <div class="hdr-set">
            <el-button link size="small" :icon="Connection" @click="showPluginModal = true">插件</el-button>
            <el-button link size="small" :icon="Folder" style="margin-left: 0;" disabled>工作目录</el-button>
            <WorkspacePicker v-model="session.workspaceRoot" />
          </div>
        </el-popover>
      </div>

      <div class="messages-wrap">
        <!-- 消息目录：浮在右侧的浮动层，放 messages-wrap 里避免参与 flex 宽度分配。 -->
        <MessageNav
          :messages="session.messages"
          :onlyInContext="onlyInContext"
          :showUserMessages="showUserMessages"
          :activeMessageId="activeMessageId"
          @scrollTo="scroll.scrollToMessage"
          @toggleOnlyInContext="setOnlyInContext(!onlyInContext)"
          @toggleShowUserMessages="setShowUserMessages(!showUserMessages)"
        />

        <!-- 本轮报错：错误事件在这里显形。以前只进 `run.error`，界面无一处读取。 -->
        <div v-if="session.runError" class="run-error">
          <span class="run-error__icon"><el-icon><WarnTriangleFilled /></el-icon></span>
          <span class="run-error__text">{{ session.runError }}</span>
          <el-button v-if="session.errorAction" link type="primary" @click="router.push(session.errorAction.to)">
            {{ session.errorAction.label }}
          </el-button>
        </div>
        <div class="messages" ref="messagesContainer" @scroll="onMessagesScroll">
        <div v-if="session.messages.length === 0" class="empty-hint">
          <p v-if="!session.sopName">这个会话没有绑定 SOP，没有流程可走。</p>
          <p v-else>向「{{ session.sopTitle || session.sopName }}」发送消息</p>
        </div>

        <!-- 每条消息独立成组件：流式时只有正在变的那条重渲，其余历史条目不进 diff。 -->
        <template v-for="item in displayItems" :key="item.key">
          <MessageItem
            v-if="item.msg"
            :msg="item.msg"
            @approve="tid => handleApprove(tid, item.msg!.id)"
            @deny="(tid, reason) => denyTool(item.msg!.id, tid, reason)"
            @preview="block => openPreview(item.msg!, block)"
            @continue="() => inputArea?.continueTurn()"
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
          :current-scene="flow.flowState?.scene ?? null"
          :current-step-type="flow.flowState?.current_step?.type ?? null"
          :sop-name="session.sopName"
          :awaiting-input="!!flow.awaitingInput"
          :input-hint="(flow.awaitingInput?.config?.input_hint as string | undefined)"
          @refresh-flow="flow.refreshFlowState(session.id)"
        />

        <!-- 快捷键提示：与真正参与匹配的是同一份 available 判定，无可用命令时整条不占位。 -->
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
      :currentSessionId="session.id"
      @select="sid => void session.select(sid)"
      @create="handleNewSession"
      @deleted="handleSessionDeleted"
    />

    <!-- ═══ Plugin Modal ═══ -->
    <PluginModal
      v-model:visible="showPluginModal"
      :sessionId="session.id"
      :plugins="pluginsCtl.plugins"
      :pluginsLoading="pluginsCtl.pluginsLoading"
      :bindings="session.bindings"
      @refresh="pluginsCtl.refreshPlugins"
      @update:bindings="session.bindings = $event"
    />

    <!-- ═══ Context View Modal ═══ -->
    <!-- ═══ Tool Preview (全屏) ═══ -->
    <ToolPreviewModal
      v-if="previewBlock"
      ref="previewModalRef"
      :block="previewBlock.block"
      @close="closePreview"
      @approve="handleApprove(previewBlock.block.id, previewBlock.messageId)"
      @deny="denyTool(previewBlock.messageId, previewBlock.block.id, $event)"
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

/* 会话设置浮层：条目竖排 */
.hdr-set {
  display: flex;
  flex-direction: column;
  gap: 8px;
  align-items: flex-start;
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
  padding: 16px 108px 16px 16px;
  display: flex;
  flex-direction: column;
  gap: 16px;
}

/* 「回到底部」浮标：钉在消息区右下角，不随内容滚动 */
.scroll-to-bottom {
  position: absolute;
  right: 140px;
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
