<script setup lang="ts">
/**
 * 切工作模式节点 —— 只换「元工具间接调用」的放行策略，瞬间完成、不发消息。紫色。
 *
 * config: { mode_id }
 *
 * 之前叫「切角色」：那时角色是会话级可切的东西。角色即流之后会话里的角色
 * 定死了，能切的只剩放行策略。
 */
import { computed, onMounted, ref } from 'vue'
import { Handle, Position } from '@vue-flow/core'
import './flowNode.css'

const props = defineProps<{
  data: { title: string; config: Record<string, unknown>; isCurrent?: boolean }
  selected?: boolean
}>()

const emit = defineEmits<{ edit: [] }>()

/** 工作模式表：本地拉，不进 provide —— 只有这个节点需要它。 */
const modes = ref<{ id: string; name: string }[]>([])

onMounted(async () => {
  try {
    const res = await fetch('/api/work-modes')
    if (res.ok) modes.value = await res.json()
  } catch (e) {
    console.warn('加载工作模式失败:', e)
  }
})

const modeName = computed(() => {
  const id = String(props.data.config?.mode_id ?? '')
  if (!id) return '（未选模式）'
  return modes.value.find(m => m.id === id)?.name ?? id
})
</script>

<template>
  <div class="flow-node node-role" :class="{ selected, current: data.isCurrent }">
    <Handle type="target" :position="Position.Left" />
    <div class="flow-title">
      <span class="type-badge">切模式</span>
      <span class="title-text">{{ data.title || '未命名' }}</span>
      <span v-if="data.isCurrent" class="current-badge" title="当前进行到此节点">▶</span>
      <button
        type="button"
        class="edit-btn nodrag nopan"
        title="编辑节点"
        @pointerdown.stop
        @click.stop="emit('edit')"
      >✏️</button>
    </div>
    <div class="flow-preview">{{ modeName }}</div>
    <Handle type="source" :position="Position.Right" />
  </div>
</template>

<style scoped>
.node-role {
  --type-color: #8b5cf6;
}
</style>
