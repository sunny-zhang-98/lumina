<script setup lang="ts">
/**
 * 指令模式：只读展示选中的指令内容。
 *
 * 「选」和「发」在这里分开：选中一条指令只是进入本模式（`ControlPanel` 的状态机），
 * 真正发送要再按一次 Enter。Esc 退回输入模式。
 *
 * 只读是刻意的 —— 指令内容就是最终要发出去的那句话，要改就回输入模式。
 *
 * 样式上和工具表单刻意不同：没有卡片外框、没有字段，只有一条左侧竖线 +
 * 正文内容。工具是「要填一堆参数」的重交互，指令是「确认一下要发这句」的轻交互。
 */
import type { Instruction } from '@/api/instructions'

defineProps<{
  instruction: Instruction
  busy?: boolean
}>()
</script>

<template>
  <div class="instruction-banner">
    <div class="content">{{ instruction.content }}</div>
    <div class="foot">
      <span v-if="instruction.note" class="note">{{ instruction.note }}</span>
      <span class="hint">Enter 发送 · Esc 返回</span>
    </div>
  </div>
</template>

<style scoped>
.instruction-banner {
  /* 外框（左侧竖线）由 `ControlPanel` 的 `.mode-panel--instruction` 提供 */
  outline: none;
}
.content {
  padding: 10px 12px;
  font-size: 13px;
  color: var(--ds-text);
  white-space: pre-wrap;
  max-height: 200px;
  overflow-y: auto;
}
.foot {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  padding: 0 12px 8px;
}
.note { font-size: 11px; color: var(--ds-text-dim); }
.hint { font-size: 11px; color: var(--ds-text-dim); }
</style>
