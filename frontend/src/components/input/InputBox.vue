<script setup lang="ts">
/**
 * 输入框本体：候选补全面板 + 语音波形 + 待发图片条 + textarea + 选图/语音按钮 + 控件栏。
 *
 * 「输入模式」整体都在这里：自己管输入框的「形」（自动增高、占位文案、聚焦 / 清空），
 * 也管补全（`useCompletionStack`）和控件栏（发送 / 存指令 / 继续 / 停止）。
 * 文本本身由父级 `ControlPanel` 持有（`v-model:text`），键盘事件原样往上送。
 */
import { computed, nextTick, onMounted, ref, watch } from 'vue'
import CompletionPanel from '@/components/CompletionPanel.vue'
import ControlBar from './ControlBar.vue'
import VoiceWave from '@/components/VoiceWave.vue'
import type { PendingImage } from '@/composables/usePendingImages'
import type {
  Instruction,
  SlashItem,
  ToolSuggestion,
} from '@/composables/quickSelectTypes'
import { useCompletionStack } from '@/composables/useCompletionStack'
import { getSop } from '@/api/flow'

const props = defineProps<{
  /** 当前文本（受控） */
  text: string
  /** 待发图片 */
  pendingImages: PendingImage[]
  /** 正在上传的图片数 */
  uploadingImages: number
  /** 流式中禁用 */
  isStreaming: boolean
  /** 流程是否在等用户输入 */
  awaitingInput: boolean
  /** 等输入时流程给的提示语 */
  inputHint?: string
  /** 当前可不可以选图（模型不支持视觉时不让选） */
  canAttachImage: boolean
  /** 语音状态：idle / recording / transcribing */
  voicePhase: string
  /** 录音秒数 */
  voiceSeconds: number
  /** 音频电平（波形） */
  voiceLevels: number[]
  /** 当前流程节点 id（候选补全的 suggest 用） */
  currentStepId: string | null
  /** 当前 SOP 名（候选补全用） */
  sopName: string | null
  /** 发送按钮可用：有文字或待发图片，且没有上传中的图 */
  canSend: boolean
  /** 发送按钮文案。非 `user_talk` 节点上它是「进入对话节点并发送」 */
  sendLabel?: string
  /** 存指令按钮可用：有文字 */
  canSaveInstruction: boolean
}>()

const emit = defineEmits<{
  'update:text': [v: string]
  keydown: [e: KeyboardEvent]
  paste: [e: ClipboardEvent]
  drop: [e: DragEvent]
  'pick-images': [e: Event]
  'remove-image': [i: number]
  'toggle-voice': []
  /** 控件栏动作 */
  send: []
  saveAsInstruction: []
  resume: []
  stop: []
  /** 补全选中：交给 ControlPanel 驱动模式切换 / 表单 */
  pickInstruction: [x: Instruction]
  pickTool: [t: ToolSuggestion]
  pickSlash: [s: SlashItem]
  pickRoute: [stepId: string, label: string]
  pickSend: [content: string]
  commitText: [kind: 'scene' | 'prune', text: string]
  commitMode: [modeId: string, label: string]
  setInput: [text: string]
}>()

// ── 补全（输入模式的一部分，归输入框管）──────────────────────────────────────

const { completion } = useCompletionStack({
  currentStepId: () => props.currentStepId,
  sopName: () => props.sopName,
  onPickInstruction: x => emit('pickInstruction', x),
  onPickTool: t => emit('pickTool', t),
  onPickSlash: s => emit('pickSlash', s),
  onPickRoute: (stepId, label) => emit('pickRoute', stepId, label),
  onPickSend: content => emit('pickSend', content),
  onCommitText: (kind, text) => emit('commitText', kind, text),
  onCommitMode: (modeId, label) => emit('commitMode', modeId, label),
  onCommitModeByName: async name => {
    const sop = props.sopName ? await getSop(props.sopName) : null
    const modes = (sop?.spec?.modes ?? {}) as Record<string, { name?: string }>
    const hit = Object.entries(modes).find(([id, m]) => (m.name ?? id) === name)
    return hit ? hit[0] : null
  },
  setInput: text => emit('setInput', text),
  onLine: text => emit('setInput', text),
})

watch(
  () => props.text,
  v => completion.type(v),
)

const textareaEl = ref<HTMLTextAreaElement | null>(null)
const MAX_INPUT_ROWS = 8

/** 自动长高：先归零量出真实内容高度，再撑开，超过 MAX_INPUT_ROWS 行就封顶。 */
function autoGrow(): void {
  const el = textareaEl.value
  if (!el) return
  el.style.height = 'auto'
  const lineHeight = parseFloat(getComputedStyle(el).lineHeight) || 22
  const maxHeight = lineHeight * MAX_INPUT_ROWS
  el.style.height = `${Math.min(el.scrollHeight, maxHeight)}px`
  el.style.overflowY = el.scrollHeight > maxHeight ? 'auto' : 'hidden'
}

watch(
  () => props.text,
  () => void nextTick(autoGrow),
)
onMounted(() => void nextTick(autoGrow))

const placeholder = computed(() => {
  if (props.awaitingInput) {
    return typeof props.inputHint === 'string' && props.inputHint.trim()
      ? props.inputHint
      : '这次要做什么（回车继续）'
  }
  return '输入消息，Enter 发送（# 指令 · : 工具 · / 更多）...'
})

function onInput(e: Event): void {
  emit('update:text', (e.target as HTMLTextAreaElement).value)
}

/** 键盘先给候选面板：它消费掉（Esc / Ctrl+j/k / Enter）就不再往上送。 */
function onKeydown(e: KeyboardEvent): void {
  if (completion.handleKey(e)) return
  emit('keydown', e)
}

function focus(): void {
  textareaEl.value?.focus()
}

function blur(): void {
  textareaEl.value?.blur()
}

function isFocused(): boolean {
  return document.activeElement === textareaEl.value
}

/** 存在且没被禁用 —— 快捷键能不能落到输入框上。 */
function canFocus(): boolean {
  return !!textareaEl.value && !textareaEl.value.disabled
}

defineExpose({ focus, blur, isFocused, canFocus })
</script>

<template>
  <!-- 候选补全面板（# / : /）-->
  <CompletionPanel
    :completion="completion"
    @pick="i => void completion.pickIndex(i)"
  />

  <!-- 提示栏：填空题（`/scene` `/prune`）等参数时显示 -->
  <div
    v-if="completion.promptText.value"
    class="completion-prompt"
    :class="{ 'completion-prompt--error': completion.promptError.value }"
  >{{ completion.promptText.value }}</div>

  <!-- 录音波形条 -->
  <div v-if="voicePhase !== 'idle'" class="voice-wave">
    <VoiceWave :levels="voiceLevels" />
  </div>

  <div class="input-box">
    <div v-if="pendingImages.length > 0 || uploadingImages > 0" class="pending-images">
      <div v-for="(p, i) in pendingImages" :key="p.assetId" class="pending-image">
        <img :src="p.previewUrl" :alt="`图片 ${i + 1}`" />
        <button
          type="button"
          class="pending-image__remove"
          title="移除"
          @click="emit('remove-image', i)"
        >×</button>
      </div>
      <div v-for="n in uploadingImages" :key="`up-${n}`" class="pending-image pending-image--loading">
        <span class="pending-image__spin"><Icon name="refresh" :size="14" /></span>
      </div>
    </div>

    <textarea
      ref="textareaEl"
      :value="text"
      @input="onInput"
      @keydown="onKeydown"
      @focus="completion.focus()"
      @blur="completion.blur()"
      @paste="emit('paste', $event as ClipboardEvent)"
      @dragover.prevent
      @drop="emit('drop', $event as DragEvent)"
      :disabled="isStreaming"
      :placeholder="placeholder"
      rows="1"
    />

    <label
      :class="['image-btn', { disabled: isStreaming || !canAttachImage }]"
      :title="
        !canAttachImage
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
        :disabled="isStreaming || !canAttachImage"
        @change="emit('pick-images', $event)"
      />
    </label>

    <button
      :class="['voice-btn', voicePhase]"
      :disabled="isStreaming || voicePhase === 'transcribing'"
      :title="
        voicePhase === 'recording'
          ? '停止录音并转写'
          : voicePhase === 'transcribing'
            ? '正在转写…'
            : '语音输入'
      "
      @click="emit('toggle-voice')"
    >
      <template v-if="voicePhase === 'recording'">
        <span class="voice-dot"></span>{{ voiceSeconds }}s
      </template>
      <template v-else-if="voicePhase === 'transcribing'">
        <span class="voice-spin"><Icon name="refresh" :size="13" /></span>转写中
      </template>
      <template v-else><Icon name="mic" :size="15" /></template>
    </button>
  </div>

  <!-- 控件栏：思考 / 提示音 / 模式 / 信任度 / 模型 + 发送 / 存指令 / 继续 / 停止 -->
  <ControlBar
    :can-send="canSend"
    :send-label="sendLabel"
    :can-save-instruction="canSaveInstruction"
    @send="emit('send')"
    @save-as-instruction="emit('saveAsInstruction')"
    @resume="emit('resume')"
    @stop="emit('stop')"
  />
</template>

<style scoped>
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

/* 提示栏：当前槽在等用户输入时的引导 / 报错 */
.completion-prompt {
  padding: 4px 10px;
  margin-bottom: 4px;
  font-size: 0.78rem;
  color: var(--ds-text-dim);
  border-left: 2px solid var(--ds-border-strong);
}

.completion-prompt--error {
  color: var(--ds-danger);
  border-left-color: var(--ds-danger);
}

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

textarea {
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

textarea::placeholder { color: var(--ds-text-dim); }

textarea:hover { border-color: var(--ds-border-strong); }

textarea:focus {
  background: var(--ds-input-bg-focus);
  border-color: var(--ds-primary-border);
  box-shadow: 0 0 0 3px var(--ds-focus-ring), 0 0 22px var(--ds-primary-glow-soft);
}

textarea:disabled { background: var(--ds-surface); }

/* 输入框禁用时按钮底色跟着变，否则框里会出现一块颜色不对的补丁 */
textarea:disabled ~ .voice-btn { background: var(--ds-surface); }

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
</style>
