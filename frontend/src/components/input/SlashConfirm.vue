<script setup lang="ts">
/**
 * `/` / `>` 固定项的确认区。选中后等 Enter 才执行。
 */
import type { SlashKind } from '@/composables/slashProvider'

defineProps<{
  label: string
  zh: string
  kind: SlashKind
  /** `>`：已选的 scene */
  sceneName?: string
  sceneLabel?: string
  /** 栈操作种类：push / replace / reset（缺省 push） */
  sceneOp?: 'push' | 'replace' | 'reset'
  /** send_command：要发的指令正文 */
  title?: string
  busy: boolean
}>()

const emit = defineEmits<{
  cancel: []
  'update:title': [value: string]
}>()
</script>

<template>
  <div class="form-head">
    <span class="form-title">{{ label }}</span>
    <span class="form-sub">{{ zh }}</span>
  </div>

  <div v-if="kind === 'enter_scene'" class="mode-line">
    <template v-if="sceneName">
      {{ sceneOp === 'reset' ? '重置栈并进入：' : sceneOp === 'replace' ? '替换栈顶：' : '压入栈：' }}
      {{ sceneLabel ?? sceneName }}
    </template>
    <template v-else>请选择情景模式</template>
  </div>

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
