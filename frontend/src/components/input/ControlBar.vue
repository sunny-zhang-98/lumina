<script setup lang="ts">
/**
 * 输入区的控件栏：左边管「这一轮怎么跑」（思考 / 提示音 / 模式 / 信任度 / 模型），
 * 右边是发送 + 流程控制（继续 / 停止）。只在输入模式渲染。
 *
 * 状态与动作全部 inject：会话状态走 `chat-session`（Pinia store），提示音 /
 * 工作模式表走 `control-bar`（ChatView provide），不接 props。
 * 唯一的外来输入是「发送按钮可用吗」—— 那是输入框自己的事（有没有字 / 图）。
 */
import { computed, inject } from 'vue'
import ModelSelector from '@/components/ModelSelector.vue'
import { useChatSession } from '@/stores/session'

/** 会话状态（思考 / 模式 id / 信任度 / 模型 / 流式中 / sessionId）直接从这边取。 */
const session = useChatSession()

/** 控制栏专有（`s` 上没有）：提示音 + 工作模式表。 */
const ctx = inject<{ value: Record<string, any> }>('control-bar')
if (!ctx) throw new Error('ControlBar 缺少 control-bar 上下文：须由 ChatView 提供')
/** 属性读取转发到 `computed.value` 上，渲染时读 `bar.x` 会自动追踪依赖。 */
const bar = new Proxy({} as Record<string, any>, {
  get: (_t, k: string) => ctx.value[k],
})

const props = defineProps<{
  /** 发送按钮可用：有文字或待发图片，且没有上传中的图 */
  canSend: boolean
  /** 发送按钮文案。非 `user_talk` 节点上它其实是「建一个对话节点并进入」 */
  sendLabel?: string
  /** 存指令按钮可用：有文字 */
  canSaveInstruction: boolean
}>()

const emit = defineEmits<{
  send: []
  saveAsInstruction: []
  resume: []
  stop: []
}>()

const trustLabel = computed(
  () =>
    (session.trustLevels as { level: number; label: string }[]).find((t) => t.level === session.trustLevel)?.label ??
    `${session.trustLevel} 档`,
)
</script>

<template>
  <div class="input-bar">
    <div class="input-opts">
      <label class="think-toggle" title="思考过程：是否让模型在回答前展开推理">
        <span class="think-label">思考</span>
        <input
          type="checkbox"
          :checked="session.showThinking"
          @change="session.showThinking = ($event.target as HTMLInputElement).checked"
        />
        <span class="toggle-slider"></span>
      </label>

      <button
        type="button"
        class="sound-toggle"
        :class="{ off: !bar.soundEnabled }"
        :title="bar.soundEnabled ? '提示音：开（点击静音）' : '提示音：静音（点击打开）'"
        @click="bar.toggleSound()"
      ><Icon :name="bar.soundEnabled ? 'sound' : 'mute'" :size="14" /></button>

      <div v-if="bar.workModes.length > 0" class="mode-picker">
        <span class="think-label" title="工作模式：元工具间接调用工具时的放行策略"><Icon name="mode" :size="12" /> 模式</span>
        <span
          class="mode-name"
          :title="
            bar.currentMode
              ? (session.modeId ? '本会话覆盖的模式' : '跟随 SOP 默认模式')
              : '跟随 SOP 默认'
          "
        >
          {{ bar.currentMode?.name ?? '跟随 SOP 默认' }}
        </span>
        <span
          v-if="!session.sopMetaTools"
          class="mode-off"
          title="这份 SOP 没开「元工具」，模型看不见 tool.invoke —— 换工作模式不会有任何效果。去 SOP 设置里打开元工具。"
        ><Icon name="warnFilled" :size="11" /> 切换不生效</span>
        <span v-if="bar.offlineModeTools.length > 0" class="mode-offline">工具离线</span>
        <button
          v-if="bar.currentModeId"
          type="button"
          class="mode-edit"
          title="编辑当前模式"
          @click="bar.editMode(bar.currentModeId)"
        ><Icon name="edit" :size="12" /></button>
      </div>

      <div v-if="session.trustLevels.length > 0" class="trust-level">
        <span
          class="trust-label"
          title="信任度：决定本会话每轮可用于思考与回答的 token 总量。到顶时会明确停下，并给出「继续」。"
        ><Icon name="lock" :size="12" /> 信任度</span>
        <div class="trust-segs">
          <button
            v-for="t in session.trustLevels"
            :key="t.level"
            :class="['trust-seg', { active: t.level === session.trustLevel }]"
            :title="`${t.emoji} ${t.label}：思考 ${t.budget_tokens} / 输出 ${t.max_tokens} tokens`"
            @click="session.changeTrustLevel(t.level)"
          >{{ t.emoji }}</button>
        </div>
        <span class="trust-name">{{ trustLabel }}</span>
      </div>

      <ModelSelector
        v-if="session.providers.length > 0"
        :providers="session.providers"
        :modelId="session.selectedModelId"
        @update:modelId="session.selectedModelId = $event"
      />
    </div>

    <div class="input-actions">
      <button
        @click="emit('send')"
        :disabled="session.isStreaming || !props.canSend"
        class="btn btn-primary"
        :title="props.sendLabel && props.sendLabel !== '发送'
          ? '当前节点不能对话：新建一个对话节点并进入'
          : '发送（Enter）'"
      >{{ props.sendLabel ?? '发送' }}</button>
      <button
        @click="emit('saveAsInstruction')"
        :disabled="session.isStreaming || !props.canSaveInstruction"
        class="btn"
        title="发送并把这个内容存为指令（Ctrl+Enter 是另一件事：接一个指令节点）"
      >存指令</button>
      <button
        @click="emit('resume')"
        :disabled="session.isStreaming || !session.id"
        class="btn btn-accent"
        title="不新增消息，让模型接着往下说"
      >继续</button>
      <button v-if="session.isStreaming" @click="emit('stop')" class="btn btn-danger">停止</button>
    </div>
  </div>
</template>

<style scoped>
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

.input-actions {
  display: flex;
  gap: 8px;
  margin-left: auto;
  flex-shrink: 0;
}
</style>
