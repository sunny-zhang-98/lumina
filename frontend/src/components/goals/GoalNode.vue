<script setup lang="ts">
/**
 * 目标节点 —— 方形卡片，状态色。
 *
 * 由 GoalsGraphView 通过 vue-flow 的 `#node-goal` 槽注入，props.data 携带
 * { title, status, description }。
 */
import { Handle, Position } from '@vue-flow/core'
import LevelBlocks from '@/views/experience/LevelBlocks.vue'
import { GOAL_STATUS_COLOR } from '@/views/experience/shared'

defineProps<{
  data: {
    title: string
    status: string
    description: string
    time_cost?: number
    money_cost?: number
    /** 三个度数（1-5，行动来源的节点才有） */
    urgency?: number | null
    importance?: number | null
    difficulty?: number | null
    /** 是否有可折叠的上游（没有就不显示三角） */
    hasUpstream?: boolean
    /** 上游是否已折叠 */
    collapsed?: boolean
    /** 直接依赖的数量（折叠时显示在三角旁） */
    upstreamCount?: number
    /** 直接子目标数（嵌套子图入口角标） */
    childCount?: number
  }
  selected?: boolean
  /** 拖动中的节点正悬停在它上面：高亮并提示可放入 */
  dropTarget?: boolean
}>()

/** 双击 → 进入子图；点三角 → 折叠/展开上游；点铅笔 → 开编辑弹窗。 */
const emit = defineEmits<{ edit: []; toggleCollapse: []; enter: [] }>()

/** status → 左侧色条颜色（灰=开始，蓝=进行中，绿=完成，黄=放弃）。共用定义在 shared.ts。 */
</script>

<template>
  <div
    class="goal-node"
    :class="{ selected, 'is-drop-target': dropTarget }"
    :style="{ '--status-color': GOAL_STATUS_COLOR[data.status] ?? 'var(--ds-text-dim)' }"
    @dblclick.stop="emit('enter')"
  >
    <Handle type="target" :position="Position.Left" />
    <div class="goal-title">
      <button
        v-if="data.hasUpstream"
        type="button"
        class="collapse-btn nodrag nopan"
        :title="data.collapsed ? '展开上游' : '折叠上游'"
        @pointerdown.stop
        @click.stop="emit('toggleCollapse')"
      >{{ data.collapsed ? `▸ ${data.upstreamCount ?? 0}` : `▾ ${data.upstreamCount ?? 0}` }}</button>
      <span>{{ data.title }}</span>
      <span
        v-if="data.childCount"
        class="child-badge"
        title="双击进入子图"
      >⊞ {{ data.childCount }}</span>
      <button
        type="button"
        class="edit-btn nodrag nopan"
        title="编辑目标"
        @pointerdown.stop
        @click.stop="emit('edit')"
      ><Icon name="edit" :size="12" /></button>
    </div>
    <LevelBlocks
      v-if="data.urgency || data.importance || data.difficulty"
      class="goal-levels"
      :urgency="data.urgency"
      :importance="data.importance"
      :difficulty="data.difficulty"
    />
    <div v-if="data.time_cost || data.money_cost" class="goal-cost">
      <span v-if="data.time_cost"><Icon name="clock" :size="11" /> {{ data.time_cost }} 小时</span>
      <span v-if="data.money_cost"><Icon name="money" :size="11" /> {{ data.money_cost }} 元</span>
    </div>
    <Handle type="source" :position="Position.Right" />
  </div>
</template>

<style scoped>
.goal-node {
  position: relative;
  min-width: 150px;
  padding: 8px 12px 8px 16px;
  border: 1px solid var(--ds-border);
  /* 状态 = 左侧色条（标签感），不再整圈染色。 */
  border-left: 5px solid var(--status-color);
  border-radius: var(--ds-r-sm);
  background: var(--ds-surface);
  font-size: 13px;
}
.goal-node.selected {
  box-shadow: 0 0 0 3px var(--ds-primary, #4f8cff);
}
/* 拖动中悬停的落点：虚线高亮 + 提示语 */
.goal-node.is-drop-target {
  outline: 2px dashed var(--ds-primary, #4f8cff);
  outline-offset: 3px;
  background: color-mix(in srgb, var(--ds-primary, #4f8cff) 8%, var(--ds-surface));
}
.goal-node.is-drop-target::after {
  content: '松开：放入成为子目标';
  position: absolute;
  left: 50%;
  bottom: -1.6em;
  transform: translateX(-50%);
  white-space: nowrap;
  font-size: 11px;
  padding: 2px 6px;
  border-radius: var(--ds-r-sm);
  background: var(--ds-primary, #4f8cff);
  color: #fff;
}
.goal-title {
  font-weight: 600;
  display: flex;
  align-items: center;
  gap: 4px;
}
.collapse-btn {
  border: none;
  background: transparent;
  color: var(--ds-text-dim);
  cursor: pointer;
  padding: 0 2px;
  font-size: 11px;
  line-height: 1;
}
.collapse-btn:hover {
  color: var(--ds-primary, #4f8cff);
}
/* 子目标角标：可进入子图的提示 */
.child-badge {
  margin-left: auto;
  padding: 0 5px;
  border-radius: var(--ds-r-lg);
  background: color-mix(in srgb, var(--ds-primary, #4f8cff) 16%, transparent);
  color: var(--ds-primary, #4f8cff);
  font-size: 11px;
  font-weight: 600;
}
/* 铅笔：平时不显眼，悬停节点才亮 */
.edit-btn {
  border: none;
  background: transparent;
  cursor: pointer;
  font-size: 11px;
  padding: 0 2px;
  opacity: 0;
  transition: opacity 0.15s;
}
.goal-node:hover .edit-btn {
  opacity: 1;
}
.goal-cost {
  display: flex;
  gap: 10px;
  margin-top: 4px;
  font-size: 11px;
  color: var(--ds-text-dim);
  white-space: nowrap;
}
/* 三个度数：与行动卡片同一套 5 段刻度 */
.goal-levels {
  display: flex;
  gap: 8px;
  margin-top: 4px;
  font-size: 11px;
  white-space: nowrap;
}
</style>
