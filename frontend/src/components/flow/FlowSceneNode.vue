<script setup lang="ts">
/**
 * 场景节点 —— 写一条 `scene` 记录，开一个新的场景段。青色。
 *
 * 它**只**负责分段，不碰工作模式：
 * - 这条记录是消息列表里的分隔线；
 * - 它是 prune 的分段边界（一段 = 最后一条 scene 之后的全部消息）。
 *
 * 以前这件事挂在「切模式」节点上，于是「想分一段」就必须顺手切个权限。
 * 拆开之后，切模式不再改动 prune 的范围。
 *
 * 没有 config：分段是固定的，唯一能改的只有标题（它就是分隔线上显示的名字）。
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
  <div class="flow-node node-scene" :class="{ selected, current: data.isCurrent }">
    <Handle type="target" :position="Position.Left" />
    <div class="flow-title">
      <span class="type-badge">场景</span>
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
    <div class="flow-preview">开启新的场景段</div>
    <Handle type="source" :position="Position.Right" />
  </div>
</template>

<style scoped>
.node-scene {
  --type-color: var(--ds-primary);
}
</style>
