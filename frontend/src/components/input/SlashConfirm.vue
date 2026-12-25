<script setup lang="ts">
/**
 * `/` 固定项的确认区：选中 `/switch_mode`、`/route` 等之后，等 Enter 才执行。
 *
 * 只显示「选了什么」，不做任何判断 —— 能不能执行由 `useQuickForm` 决定。
 */
import type { SlashKind } from '@/composables/slashProvider'

defineProps<{
  /** 固定项的英文名（主显示，也是匹配键） */
  label: string
  /** 中文名（副标题） */
  zh: string
  /** 是哪一个固定项 */
  kind: SlashKind
  /** switch_mode：已选的模式 */
  modeId?: string
  modeLabel?: string
  /** route：已选的用户节点 */
  targetStepId?: string
  targetLabel?: string
  /** prune / scene：节点标题（要写进新建节点的 `title`） */
  title?: string
  /** 提交中（按钮禁用） */
  busy: boolean
}>()

const emit = defineEmits<{
  cancel: []
  /** prune / scene 的标题输入 */
  'update:title': [value: string]
}>()
</script>

<template>
  <div class="form-head">
    <span class="form-title">{{ label }}</span>
    <span class="form-sub">{{ zh }}</span>
  </div>
  <div v-if="kind === 'switch_mode'" class="mode-line">
    {{ modeId ? `模式：${modeLabel ?? modeId}` : '请选择工作模式' }}
  </div>
  <div v-if="kind === 'route'" class="mode-line">
    {{ targetStepId ? `跳转到：${targetLabel ?? targetStepId}` : '请选择场景节点' }}
  </div>
  <!-- prune / scene 需要给新建的节点起个名字（写进 sop.yaml 的 `title`） -->
  <div v-if="kind === 'prune' || kind === 'scene'" class="title-line">
    <el-input
      :model-value="title ?? ''"
      size="small"
      placeholder="节点标题"
      @update:model-value="emit('update:title', $event)"
    />
  </div>
  <!-- send_command：要发出去的那条指令正文（选中后预填，可改） -->
  <div v-if="kind === 'send_command'" class="title-line">
    <el-input
      :model-value="title ?? ''"
      size="small"
      placeholder="要发送的指令内容"
      @update:model-value="emit('update:title', $event)"
    />
  </div>
  <div class="form-actions">
    <span class="form-hint">Enter 确认 · Esc 返回</span>
    <el-button size="small" :disabled="busy" @mousedown.prevent="emit('cancel')">取消</el-button>
  </div>
</template>

<style scoped>
.form-head {
  display: flex;
  align-items: baseline;
  gap: 8px;
  padding: 8px 12px;
  border-bottom: 1px solid var(--ds-border);
}
.form-title { font-size: 13px; color: var(--ds-text); }
.form-sub { font-size: 11px; color: var(--ds-text-dim); }
.mode-line {
  padding: 10px 12px;
  font-size: 13px;
  color: var(--ds-text);
}
.title-line {
  padding: 10px 12px;
}
.form-actions {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  padding: 8px 12px;
  border-top: 1px solid var(--ds-border);
}
.form-hint { font-size: 11px; color: var(--ds-text-dim); }
</style>
