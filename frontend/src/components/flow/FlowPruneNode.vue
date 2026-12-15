<script setup lang="ts">
/**
 * 清理节点 —— 把最近一条场景记录之后、没打过标记的消息标成删除（exclude）。
 *
 * 没有 config：删哪些是固定的（那条 scene 之后的、action 为空的全部），
 * 唯一能改的只有标题。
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
  <div class="flow-node node-prune" :class="{ selected, current: data.isCurrent }">
    <Handle type="target" :position="Position.Left" />
    <div class="flow-title">
      <span class="type-badge">清理</span>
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
    <div class="flow-preview">标记删除本轮未保留的消息</div>
    <Handle type="source" :position="Position.Right" />
  </div>
</template>

<style scoped>
.node-prune {
  --type-color: var(--ds-danger);
}
</style>
