<script setup lang="ts">
/**
 * 用户对话节点 —— 流程的停点。蓝色。
 *
 * 文档要求「设为 start」只在这种节点上开放（后端不校验，纯前端约束）。
 * 由 FlowEditor 通过 vue-flow 的 `#node-flow-user` 槽注入。
 */
import { Handle, Position } from '@vue-flow/core'
import './flowNode.css'

defineProps<{
  data: { title: string; isStart: boolean; isCurrent?: boolean }
  selected?: boolean
}>()

const emit = defineEmits<{ edit: []; setStart: [] }>()
</script>

<template>
  <div class="flow-node node-user" :class="{ selected, current: data.isCurrent }">
    <Handle type="target" :position="Position.Left" />
    <div class="flow-title">
      <span class="type-badge">用户对话</span>
      <span class="title-text">{{ data.title || '未命名' }}</span>
      <span v-if="data.isCurrent" class="current-badge" title="当前进行到此节点">▶</span>
      <span v-if="data.isStart" class="start-badge" title="start 节点"><Icon name="star" :size="11" /></span>
      <button
        type="button"
        class="edit-btn nodrag nopan"
        title="编辑节点"
        @pointerdown.stop
        @click.stop="emit('edit')"
      ><Icon name="edit" :size="12" /></button>
    </div>
    <button
      v-if="!data.isStart"
      type="button"
      class="start-btn nodrag nopan"
      @pointerdown.stop
      @click.stop="emit('setStart')"
    >设为 start</button>
    <Handle type="source" :position="Position.Right" />
  </div>
</template>

<style scoped>
.node-user {
  --type-color: #4f8cff;
}
</style>
