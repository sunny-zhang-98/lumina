<script setup lang="ts">
/**
 * 指令候选面板：输入框里敲 `#` 后向上弹出的候选列表。
 *
 * 纯展示，状态全在 `useInstructionMode`。点击即选中该条；键盘（Ctrl+j/k、
 * Enter）由 ChatView 的 textarea 处理，这里只管渲染与鼠标。
 */
import type { Instruction } from '@/api/instructions'

defineProps<{
  /** 当前窗口内的那一段（最多 10 条） */
  candidates: Instruction[]
  /** 窗口内起始下标，用于回算真实下标 */
  offset: number
  /** 高亮项在窗口内的行号 */
  highlightRow: number
}>()

const emit = defineEmits<{
  pick: [index: number]
}>()
</script>

<template>
  <div v-if="candidates.length" class="instruction-panel">
    <div
      v-for="(item, i) in candidates"
      :key="item.id ?? item.content + i"
      class="candidate"
      :class="{ active: i === highlightRow }"
      @mousedown.prevent="emit('pick', offset + i)"
    >
      <span class="content">{{ item.content }}</span>
      <span class="meta">
        <span v-if="item.from_history" class="frequent">常用</span>
        <span v-if="item.note" class="note">{{ item.note }}</span>
        <span class="count">×{{ item.use_count }}</span>
      </span>
    </div>
  </div>
</template>

<style scoped>
.instruction-panel {
  position: absolute;
  left: 0;
  right: 0;
  bottom: 100%;
  margin-bottom: 6px;
  background: var(--ds-surface);
  border: 1px solid var(--ds-border-strong);
  border-radius: 10px;
  box-shadow: 0 8px 30px rgba(0, 0, 0, 0.28);
  max-height: none;
  overflow: hidden;
  z-index: 30;
}
.candidate {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 10px;
  padding: 8px 12px;
  cursor: pointer;
  font-size: 13px;
  color: var(--ds-text);
}
.candidate.active {
  background: rgba(139, 92, 246, 0.18);
}
.content {
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.meta {
  display: flex;
  align-items: center;
  gap: 8px;
  flex-shrink: 0;
  color: var(--ds-text-dim);
  font-size: 12px;
}
.note {
  max-width: 120px;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.frequent {
  padding: 0 6px;
  border-radius: 4px;
  background: rgba(139, 92, 246, 0.22);
  color: #b39dff;
  font-size: 11px;
  line-height: 16px;
}
.count {
  font-variant-numeric: tabular-nums;
}
</style>
