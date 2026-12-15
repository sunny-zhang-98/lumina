<script setup lang="ts">
/**
 * 切工作模式节点 —— 只换「元工具间接调用」的放行策略，瞬间完成、不发消息。紫色。
 *
 * config: { mode_id }
 *
 * 它**只切模式**，不写 `scene`、不分段 —— 分段是 `scene` 节点的职责，
 * 两件事拆开之后「想分一段」不必顺手切个权限。
 */
import { computed } from 'vue'
import { Handle, Position } from '@vue-flow/core'
import './flowNode.css'

const props = defineProps<{
  data: {
    title: string
    config: Record<string, unknown>
    isCurrent?: boolean
    /**
     * 当前 SOP 的模式表（`id → 名字`）。
     *
     * 由 `FlowEditor` 从**草稿**里传下来，节点自己不再发请求 —— 以前它去拉
     * `/api/work-modes`，那个接口早随角色体系删了，于是画布上永远显示
     * 「（未选模式）」。从草稿取还有个好处：刚在右侧栏改完名字，画布立刻跟着变。
     */
    modes?: { id: string; name: string }[]
  }
  selected?: boolean
}>()

const emit = defineEmits<{ edit: [] }>()

const modeName = computed(() => {
  const id = String(props.data.config?.mode_id ?? '')
  if (!id) return '（未选模式）'
  const list = props.data.modes ?? []
  return list.find(m => m.id === id)?.name ?? id.slice(0, 8)
})
</script>

<template>
  <div class="flow-node node-mode" :class="{ selected, current: data.isCurrent }">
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
      ><Icon name="edit" :size="12" /></button>
    </div>
    <div class="flow-preview">{{ modeName }}</div>
    <Handle type="source" :position="Position.Right" />
  </div>
</template>

<style scoped>
.node-mode {
  --type-color: var(--ds-accent);
}
</style>
