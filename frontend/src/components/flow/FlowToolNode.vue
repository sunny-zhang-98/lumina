<script setup lang="ts">
/**
 * 工具调用节点 —— 固定参数、不问审批、不起 LLM 循环，跑一次工具就往下走。
 *
 * 与「发指令」的分水岭：那个要跑一整轮消息循环（LLM + 工具 + token）；
 * 这个只是「到点了，去把这个工具执行掉」，确定性、可预期、不花钱。
 */
import { computed } from 'vue'
import { Handle, Position } from '@vue-flow/core'
import './flowNode.css'

const props = defineProps<{
  data: { title: string; config: Record<string, unknown>; isCurrent?: boolean }
  selected?: boolean
}>()

const emit = defineEmits<{ edit: [] }>()

const tool = computed(() => String(props.data.config?.tool ?? ''))
</script>

<template>
  <div class="flow-node node-tool" :class="{ selected, current: data.isCurrent }">
    <Handle type="target" :position="Position.Left" />
    <div class="flow-title">
      <span class="type-badge">调工具</span>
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
    <div class="flow-preview">{{ tool || '未选择工具' }}</div>
    <Handle type="source" :position="Position.Right" />
  </div>
</template>

<style scoped>
.node-tool {
  --type-color: #0d9488;
}
</style>
