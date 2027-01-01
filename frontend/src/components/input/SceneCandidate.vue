<script setup lang="ts">
/**
 * 场景候选的自定义渲染（`Candidate.render`）。
 *
 * 跟 `FlowBar` 用同一套流程链组件 `FlowChain` —— 候选列表里看到的场景样子
 * 和头顶流程条上的一模一样，不用记两套视觉。
 *
 * 只负责显示：选中态与点击由 `CompletionPanel` 负责 —— 这里不要绑 click。
 */
import { computed } from 'vue'
import FlowChain from '@/components/flow/FlowChain.vue'
import type { FlowChainNode } from '@/api/flow'
import type { SceneStepMeta } from '@/api/sop'

const props = defineProps<{
  /** 场景标题（没填就是场景名）。 */
  title: string
  /** 场景名（文件名）。 */
  name: string
  /** 场景里的流链。 */
  chain: SceneStepMeta[]
}>()

/** 场景的 steps → FlowChain 认的节点形状。 */
const nodes = computed<FlowChainNode[]>(() =>
  props.chain.map(n => ({
    step_id: n.id,
    title: n.title,
    type: n.type,
  })),
)
</script>

<template>
  <div class="sc-cand">
    <span class="sc-cand__name">{{ name }}</span>
    <span class="sc-cand__title">{{ title }}</span>
    <FlowChain v-if="nodes.length" class="sc-cand__chain" :nodes="nodes" />
    <span v-else class="sc-cand__empty">（空场景）</span>
  </div>
</template>

<style scoped>
/* 单行：固定的 name / title 宽度 + 剩余的链 */
.sc-cand {
  display: flex;
  align-items: center;
  gap: 8px;
  min-width: 0;
}
.sc-cand__name {
  width: 120px;
  flex-shrink: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.sc-cand__title {
  width: 120px;
  flex-shrink: 0;
  color: var(--ds-text-dim);
  font-size: 11px;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.sc-cand__chain {
  min-width: 0;
  flex: 1;
}
.sc-cand__empty {
  color: var(--ds-text-dim);
  font-size: 11px;
  opacity: 0.6;
  flex-shrink: 0;
}
</style>
