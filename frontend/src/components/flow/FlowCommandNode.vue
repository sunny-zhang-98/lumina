<script setup lang="ts">
/**
 * 发指令节点 —— 存一整套发送参数，执行时发消息并跑完一轮循环。绿色。
 *
 * config: { content, thinking, trust_level, model_id, max_loops }
 */
import { Handle, Position } from '@vue-flow/core'
import './flowNode.css'

defineProps<{
  data: { title: string; config: Record<string, unknown>; isCurrent?: boolean }
  selected?: boolean
}>()

const emit = defineEmits<{ edit: [] }>()
</script>

<template>
  <div class="flow-node node-command" :class="{ selected, current: data.isCurrent }">
    <Handle type="target" :position="Position.Left" />
    <div class="flow-title">
      <span class="type-badge">发指令</span>
      <span class="title-text">{{ data.title || '未命名' }}</span>
      <span v-if="data.isCurrent" class="current-badge" title="当前进行到此节点">▶</span>
      <button
        type="button"
        class="edit-btn nodrag nopan"
        title="编辑节点"
        @pointerdown.stop
        @click.stop="emit('edit')"
      ><Icon name="edit" :size="12" /></button>
    </div>
    <div class="flow-preview">{{ String(data.config?.content ?? '') || '（空指令）' }}</div>
    <Handle type="source" :position="Position.Right" />
  </div>
</template>

<style scoped>
.node-command {
  --type-color: var(--ds-success);
}
</style>
