<script setup lang="ts">
/**
 * 输入区：把「和输入相关的全部东西」内聚到一个组件。
 *
 * 包含：三模式状态机（input / instruction / tool）、候选列表、工具参数表单、
 * 指令只读区、图片待发条、语音条、键盘拦截、控件栏，以及**发送这一整套动作**
 * （发消息、继续、补流、中断、存指令）。
 *
 * 「发送」的逻辑在这里而不是 ChatView，因为触发点在这里：按钮、Enter、Ctrl+Enter
 * 都在输入区。ChatView 只持有整页共享的状态（`sessionId` / `messages` /
 * `isStreaming`），通过 `useChatCore()` 注入，用 setter 回写。
 *
 * 输入框自身的「形」（自动增高、占位文案、聚焦 / 清空）在 `InputBox.vue`。
 *
 * 三模式：
 *   - input        输入框可输，Enter 发送消息（`#` `:` `/` 触发候选）
 *   - instruction  只读展示选中的指令，Enter 发送，Esc 返回
 *   - tool         工具 / 固定项：表单或确认区，Enter 执行，Esc 返回
 *
 * 「选」和「发」分开：候选列表里选中只进模式，Enter 才执行。
 */
import { computed, nextTick, ref, watch } from 'vue'
import { ElMessage } from 'element-plus'
import FlowBar from './FlowBar.vue'
import InputBox from './InputBox.vue'
import InstructionBanner from './InstructionBanner.vue'
import SlashConfirm from './SlashConfirm.vue'
import ToolFormPanel from './ToolFormPanel.vue'
import { cmd, useCommands } from '@/composables/useCommands'
import { useChatCore } from '@/composables/useChatCore'
import { useInputMode } from '@/composables/useInputMode'
import { useInputKeys } from '@/composables/useInputKeys'
import { usePendingImages } from '@/composables/usePendingImages'
import type { PendingImage } from '@/composables/usePendingImages'
import { useQuickForm } from '@/composables/useQuickForm'
import { useSendTurn } from '@/composables/useSendTurn'
import { useVoiceInput } from '@/composables/useVoiceInput'
import { createInstruction, touchInstruction } from '@/api/instructions'
import { applyAfter } from '@/api/quickActions'
import { nextStep } from '@/api/flow'
import { getFlowEditor } from '@/composables/useFlowEditor'
import type { Instruction, SlashItem, ToolSuggestion } from '@/composables/quickSelectTypes'
import type { Provider } from '@/api/chat'
import type { StepType } from '@/api/flow'

const props = defineProps<{
  /** 当前流程节点 id（工具 suggest 用） */
  currentStepId: string | null
  /** 当前流程节点类型。`user_talk` 才允许自由对话（约定，不做成节点属性） */
  currentStepType?: StepType | null
  /** 当前 SOP 名 */
  sopName: string | null
  /** 流程是否在等用户输入（Enter 交给流程） */
  awaitingInput: boolean
  /** 等输入时流程给的提示语 */
  inputHint?: string
  /** 可选模型（带 `vision` 标记）。用来判断当前模型能不能看图。 */
  providers: Provider[]
  /** 当前选中的模型 id。 */
  selectedModelId: string | null
}>()

const emit = defineEmits<{
  /** 流程 / 节点被改后刷新（插节点、切模式） */
  refreshFlow: []
}>()

/** 整页共享的会话状态（`sessionId` / `messages` / `isStreaming` / 模型 / 思考…）。 */
const core = useChatCore()

/**
 * 当前模型能不能看图。
 *
 * `providers` 里带了每个模型的 `vision` 标记（缺省 false）。置灰图片按钮而不是
 * 让用户传完再被后端拒 —— 后端那层仍然保留，因为模型可能在会话中途被换掉。
 */
const modelVision = computed<boolean>(() => {
  const id = props.selectedModelId
  if (!id) return false
  for (const p of props.providers) {
    const m = p.models.find(x => x.id === id)
    if (m) return Boolean(m.vision)
  }
  return false
})

/** 「发送一轮」整套动作：发消息 / 启动 run / 继续 / 补流 / 中断。 */
const { sendMessage, continueTurn, resume, stop } = useSendTurn(core)

// ── 输入文本 ────────────────────────────────────────────────────────────────

const inputText = ref('')
/** 输入框组件的实例：聚焦 / 清空 / 判焦点都走它。 */
const inputBox = ref<InstanceType<typeof InputBox> | null>(null)

// ── 模式 + 补全 + 表单 ──────────────────────────────────────────────────────

const inputMode = useInputMode()
const quickForm = useQuickForm({
  sessionId: () => core.sessionId,
  currentStepId: () => props.currentStepId,
  sopName: () => props.sopName,
  onNodeInserted: () => emit('refreshFlow'),
  onSendText: content => void sendMessage({ text: content, images: [] }),
  onDone: () => {
    inputMode.backToInput()
    inputText.value = ''
  },
})

/**
 * 补全的数据源与渲染都归 `InputBox`（输入模式的一部分），这里只接它选中的结果：
 * 把选中项推进模式状态机，并初始化快捷表单。
 */
function onPickInstruction(x: Instruction): void {
  inputMode.pickInstruction(x)
  quickForm.init({})
}

function onPickTool(t: ToolSuggestion): void {
  inputMode.pickTool(t)
  quickForm.init({ tool: t })
}

function onPickSlash(s: SlashItem): void {
  inputMode.pickSlash(s)
  quickForm.init({ slash: { item: s } })
}

function onPickMode(modeId: string, label: string): void {
  // 兼容旧路径：直接进 confirm 态
  const s: SlashItem = { kind: 'switch_mode', label: 'switch_mode', zh: '切换工作模式' }
  inputMode.pickSlash(s)
  inputMode.pickMode(modeId, label)
  quickForm.init({ slash: { item: s, modeId, modeLabel: label } })
}

/**
 * `switch_mode` 提交：候选选中或手打模式名后，Enter 直接建节点并走上去。
 */
function onCommitMode(modeId: string, label: string): void {
  const item: SlashItem = { kind: 'switch_mode', label: 'switch_mode', zh: '切换工作模式' }
  inputMode.pickSlash(item)
  inputMode.pickMode(modeId, label)
  quickForm.init({ slash: { item, modeId, modeLabel: label } })
  void quickForm.submit(
    { slash: { item, modeId, modeLabel: label } },
    true,
  )
}

function onPickRoute(stepId: string, label: string): void {
  // 同上：二级补全选出一个 `user_talk` 节点，进确认态等 Enter 跳。
  const s: SlashItem = { kind: 'route', label: '场景跳转', zh: '跳到某个场景节点' }
  inputMode.pickSlash(s)
  inputMode.pickRoute(stepId, label)
  quickForm.init({ slash: { item: s, targetStepId: stepId, targetLabel: label } })
}

/** `/send_command` 选中一条已存指令：进确认态，Enter 才发。 */
function onPickSend(content: string): void {
  const s: SlashItem = { kind: 'send_command', label: 'send_command', zh: '发送一条指令' }
  inputMode.pickSlash(s)
  quickForm.init({ slash: { item: s } })
  quickForm.setField('__title', content)
}

/** 填空题选中命令后把 `/scene ` 写回输入框（光标在末尾）。 */
function onSetInput(text: string): void {
  inputText.value = text
  void nextTick(() => inputBox.value?.focus())
}

/** 填空题按 Enter：`/scene <标题>` / `/prune <标题>`。 */
function onCommitText(kind: 'scene' | 'prune', text: string): void {
  const item: SlashItem = {
    kind,
    label: kind,
    zh: kind === 'scene' ? '场景分隔' : '清理（本场景未标记的消息）',
    nodeType: kind,
  }
  inputMode.pickSlash(item)
  quickForm.init({ slash: { item } })
  quickForm.setField('__title', text)
  void quickForm.submit({ slash: { item } }, true)
}

// ── 发送 / 执行 ──────────────────────────────────────────────────────────────

function confirmInstruction(): void {
  const x = inputMode.instruction()
  if (!x) return
  inputMode.backToInput()
  // 历史候选项（id === null）不计次
  if (x.id !== null && !x.from_history) {
    touchInstruction(x.id).catch(e => console.error('Failed to count use:', e))
  }
  void saveAsInstructionText(x.content)
}

function confirmTool(withNode: boolean): void {
  void quickForm.submit(
    { tool: inputMode.tool(), slash: inputMode.slash() },
    withNode,
  )
}

const { interceptKey } = useInputKeys({
  inputMode,
  awaitingInput: () => props.awaitingInput,
  sendFlowInput: () => {
    const text = inputText.value.trim()
    if (!text) return
    inputText.value = ''
    void sendFlowInput(text)
  },
  confirmInstruction,
  confirmTool,
})

function handleKeydown(e: KeyboardEvent): void {
  if (interceptKey(e)) return
  // Ctrl+Enter：在当前节点后接一个指令节点（send_command）并执行
  if (e.key === 'Enter' && e.ctrlKey) {
    e.preventDefault()
    const text = inputText.value.trim()
    if (text) {
      inputText.value = ''
      void createInstructionNode(text)
    }
    return
  }
  if (e.key === 'Enter' && !e.shiftKey) {
    e.preventDefault()
    doSend()
  }
}

/** 模式面板上的键盘：Enter / Esc 也走同一套拦截（面板没焦点时也能用）。 */
function handleModeKey(e: KeyboardEvent): void {
  if (interceptKey(e)) return
}

/** 进入模式后把焦点挪到模式面板，否则键盘事件没有落点。
 *  有工具参数表单时优先聚焦第一个输入控件，方便直接打字。 */
const modePanelEl = ref<HTMLElement | null>(null)
watch(
  () => inputMode.mode.value,
  m => {
    if (m === 'input') {
      void nextTick(() => inputBox.value?.focus())
      return
    }
    void nextTick(() => {
      const first = modePanelEl.value?.querySelector<HTMLElement>(
        'input, textarea, [role="combobox"]',
      )
      ;(first ?? modePanelEl.value)?.focus()
    })
  },
)

// ── 待发图片 ────────────────────────────────────────────────────────────────

const images = usePendingImages()

// ── 语音 ──────────────────────────────────────────────────────────────────────

const voice = useVoiceInput({
  onResult: text => {
    inputText.value = inputText.value ? inputText.value + text : text
    inputBox.value?.focus()
  },
  onError: msg => ElMessage.error(msg),
})

// ── 发送 ─────────────────────────────────────────────────────────────────────

/** 只有 `user_talk` 节点能自由对话 —— 这是约定，不是节点属性。 */
const isUserTalk = computed(() => props.currentStepType === 'user_talk')

/** 发送按钮文案：非 `user_talk` 节点上按下其实是「新建对话节点并进入」。 */
const sendLabel = computed(() => (isUserTalk.value ? '发送' : '进入对话节点并发送'))

/** 发送按钮可用：有文字或待发图片，且没有上传中的图。 */
const canSend = computed(
  () =>
    !!(inputText.value.trim() || images.pendingImages.value.length) &&
    images.uploadingImages.value === 0,
)

/**
 * 非 `user_talk` 节点上「发送」变成「建一个 user_talk 节点并进入」。
 *
 * 顺序不能反：先把节点连上去、等流程真的停在它上面（WS 推 `flow_state`），
 * 再把这段文字当普通消息发出去。没停在 `user_talk` 上就发，消息会挂在旧节点上。
 */
async function enterTalkAndSend(text: string, pending: PendingImage[]): Promise<void> {
  const sid = core.sessionId
  const after = props.currentStepId
  if (!sid || !after || !props.sopName) {
    ElMessage.error('当前会话没有绑 SOP 或节点')
    return
  }
  const { node_id } = await applyAfter(props.sopName, after, {
    type: 'user_talk',
    title: text.slice(0, 50) || '对话',
    config: {},
  })
  emit('refreshFlow')
  await nextStep(sid, node_id)
  const flow = getFlowEditor()
  if (flow) await flow.waitForNode(node_id)
  await sendMessage({ text, images: pending })
}

function doSend(): void {
  const text = inputText.value.trim()
  if (!canSend.value || core.isStreaming) return
  const pending = images.clear()
  inputText.value = ''
  if (isUserTalk.value) {
    void sendMessage({ text, images: pending })
  } else {
    void enterTalkAndSend(text, pending)
  }
}

/** 发送并把这个内容存为指令；保存失败给出可见提示，但不影响发送。 */
async function saveAsInstructionText(text: string): Promise<void> {
  try {
    await createInstruction(text)
  } catch (e) {
    console.warn('保存指令失败:', e)
    ElMessage.error('保存指令失败')
  }
  await sendMessage({ text, images: [] })
}

/**
 * Ctrl+Enter：在当前位置后面接一个 `send_command` 节点并走上去。
 *
 * 「连接法」和 `/scene` 一样：`apply-after` 接节点 → `nextStep` 走上去 →
 * 等流程停在该节点（`send_command` 是执行器里跑的那一类，不是停点，会被
 * 一路推着跑完）。不新建指令库条目，也不算「存指令」了。
 */
async function createInstructionNode(text: string): Promise<void> {
  const sid = core.sessionId
  const after = props.currentStepId
  if (!sid || !after || !props.sopName) {
    ElMessage.error('当前会话没有绑 SOP 或节点')
    return
  }
  const { node_id } = await applyAfter(props.sopName, after, {
    type: 'send_command',
    title: text.slice(0, 50) || '指令',
    config: { content: text },
  })
  emit('refreshFlow')
  await nextStep(sid, node_id)
}

function saveAsInstruction(): void {
  const text = inputText.value.trim()
  if (text) void saveAsInstructionText(text)
}

/** 等输入时把一句话交给流程节点（走 ChatView 提供的提交入口，带 waitForStop 轮询）。 */
async function sendFlowInput(text: string): Promise<void> {
  await core.submitFlowInput(text)
}

// ── 外部可调 ────────────────────────────────────────────────────────────────

defineExpose({
  clear: () => {
    inputText.value = ''
  },
  resume,
  stop,
  continueTurn,
})

// ── 快捷键：这三条只操作输入框自身，注册在这里，ChatView 不再转发 ───────────

const { register: registerCommands } = useCommands()

registerCommands(
  cmd('chat.focusInput', ['i'], 'chat', '聚焦输入框')(
    // 流式中输入框是 disabled 的，聚焦了也打不了字，不如不响
    () => inputBox.value?.canFocus() ?? false,
    () => inputBox.value?.focus(),
  ),
  {
    ...cmd('chat.blurInput', ['Escape'], 'chat', '取消聚焦')(
      /*
       * `when` 卡死到**聊天输入框本身**，而不是「在任何输入框里」。
       *
       * 理由：拒绝理由框（`MessageItem`）自己绑了 Esc 用来取消。它的 keydown 会
       * 冒泡到 window，如果这里只写 `allowInInput: true`，用户按一下 Esc 会
       * 同时触发「取消拒绝」和「输入框失焦」—— 一次退两层。`activeElement` 是
       * 唯一能分清这两个框的东西。
       */
      () => inputBox.value?.isFocused() ?? false,
      () => inputBox.value?.blur(),
    ),
    allowInInput: true,
  },
  cmd('chat.voice', ['v'], 'chat', '语音输入')(
    /*
     * 和麦克风按钮走同一个 `toggle()` —— 快捷键不该有第二套行为。
     * 流式中不让开：按钮那边也是禁用的，两处必须一致，否则会出现
     * 「按钮灰着但按 v 能录」。
     *
     * 转写中再按 v 什么都不会发生（`toggle` 自己忽略），这是对的：
     * 上传已经在跑，反悔没有意义。
     */
    () => !core.isStreaming,
    () => voice.toggle(),
  ),
)

const slashItem = computed(() => inputMode.slash())
const toolData = computed(() => inputMode.tool())
const instructionData = computed(() => inputMode.instruction())
</script>

<template>
  <div class="input-area-root">
    <!-- 流程条：只在 input 模式显示 -->
    <template v-if="inputMode.mode.value === 'input'">
      <FlowBar :session-id="core.sessionId" />
    </template>

    <div
      v-if="inputMode.mode.value === 'tool'"
      ref="modePanelEl"
      class="mode-panel"
      tabindex="-1"
      @keydown="handleModeKey"
    >
      <!-- `/` 固定项的确认区 -->
      <SlashConfirm
        v-if="slashItem"
        :label="slashItem.item.label"
        :zh="slashItem.item.zh"
        :kind="slashItem.item.kind"
        :mode-id="slashItem.modeId"
        :mode-label="slashItem.modeLabel"
        :target-step-id="slashItem.targetStepId"
        :target-label="slashItem.targetLabel"
        :title="String(quickForm.values.value.__title ?? '')"
        :busy="quickForm.busy.value"
        @update:title="v => quickForm.setField('__title', v)"
        @cancel="inputMode.backToInput()"
      />
      <!-- 工具：工具名 + 参数表单 -->
      <ToolFormPanel
        v-else-if="toolData"
        :tool="toolData"
        :values="quickForm.values.value"
        :busy="quickForm.busy.value"
        @update-field="quickForm.setField"
        @submit="confirmTool"
        @cancel="inputMode.backToInput()"
      />
    </div>

    <div
      v-else-if="inputMode.mode.value === 'instruction' && instructionData"
      ref="modePanelEl"
      class="mode-panel mode-panel--instruction"
      tabindex="-1"
      @keydown="handleModeKey"
    >
      <InstructionBanner :instruction="instructionData" />
    </div>

    <!-- 输入模式：候选列表 + 输入框 + 控件栏，全部在 InputBox 内 -->
    <template v-if="inputMode.mode.value === 'input'">
      <InputBox
        ref="inputBox"
        v-model:text="inputText"
        :pending-images="images.pendingImages.value"
        :uploading-images="images.uploadingImages.value"
        :awaiting-input="awaitingInput"
        :input-hint="inputHint"
        :is-streaming="core.isStreaming"
        :can-attach-image="modelVision"
        :voice-phase="voice.phase.value"
        :voice-seconds="voice.seconds.value"
        :voice-levels="voice.levels.value"
        :current-step-id="currentStepId"
        :sop-name="sopName"
        :can-send="canSend"
        :send-label="sendLabel"
        :can-save-instruction="!!inputText.trim()"
        @keydown="handleKeydown"
        @paste="images.onPaste"
        @drop="images.onDrop"
        @pick-images="images.onPickImages"
        @remove-image="images.removePendingImage"
        @toggle-voice="voice.toggle()"
        @send="doSend"
        @save-as-instruction="saveAsInstruction"
        @resume="void resume()"
        @stop="stop"
        @pick-instruction="onPickInstruction"
        @pick-tool="onPickTool"
        @pick-slash="onPickSlash"
        @pick-route="onPickRoute"
        @pick-send="onPickSend"
        @commit-text="onCommitText"
        @commit-mode="onCommitMode"
        @set-input="onSetInput"
      />
    </template>
  </div>
</template>

<style scoped>
.input-area-root { position: relative; }

.mode-panel {
  margin-bottom: 6px;
  background: var(--ds-surface);
  border: 1px solid var(--ds-border-strong);
  border-radius: var(--ds-r-md, 8px);
  outline: none;
}

/* 指令模式：只读展示，不该长得像工具表单 —— 无外框，左侧一条竖线当"横幅" */
.mode-panel--instruction {
  background: transparent;
  border: none;
  border-left: 3px solid var(--ds-accent);
  border-radius: 0;
}
</style>
