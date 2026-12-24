<script setup lang="ts">
/**
 * 流程条：运行时头顶一行显示「进行中 + 当前节点」，后面紧跟下游卡片（流待选）；
 * 否则只留入口（编辑流程）。属于输入模式的一部分。
 */
import type { FlowChoice, FlowRuntimeState } from '@/api/flow'

defineProps<{
  /** 当前会话 id（null = 还没建，整条不渲染） */
  sessionId: string | null
  /** 当前流程状态（null = 还没有流程） */
  flowState?: FlowRuntimeState | null
  /** 下游可选卡片 */
  flowChoices: FlowChoice[]
  /** 没有卡片时的原因说明 */
  flowHint?: string | null
  /** 待选批次序号：变了整批重建 + 动画重播 */
  choiceEpoch: number
  /** 流程是否在等用户输入 */
  awaitingInput: boolean
}>()

const emit = defineEmits<{
  /** 打开流程编辑器 */
  editFlow: []
  /** 选中一张待选卡片 */
  pickChoice: [c: FlowChoice]
}>()
</script>

<template>
  <div v-if="sessionId" class="flow-bar">
    <button
      type="button"
      class="flow-edit"
      title="编辑当前 SOP 的流程（f）"
      @click="emit('editFlow')"
    ><Icon name="edit" :size="12" /></button>
    <template v-if="flowState?.current_step">
      <span class="flow-status">
        <span class="flow-status-dot" />
        <span class="flow-status-label">当前节点</span>
        <span class="flow-status-node">{{ flowState.current_step.title || '未命名节点' }}</span>
      </span>
    </template>
    <span v-if="awaitingInput" class="flow-hint">在等你的输入，回车继续</span>
    <template v-if="flowChoices.length">
      <span class="flow-hint">流程待选：</span>
      <button
        v-for="(c, i) in flowChoices"
        :key="`${choiceEpoch}-${c.target_step_id}`"
        :style="{ animationDelay: `${i * 60}ms` }"
        type="button"
        class="flow-choice"
        :class="`t-${c.type}`"
        @click="emit('pickChoice', c)"
      >{{ c.label || c.title }}</button>
    </template>
    <span v-else-if="flowHint" class="flow-hint flow-hint-warn">{{ flowHint }}</span>
  </div>
</template>

<style scoped>
/* 流程条（流待选）──────────────────────────────────────────────────────── */

.flow-status {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  padding: 3px 8px;
  border: 1px solid var(--ds-border);
  border-radius: var(--ds-r-sm);
  background: var(--ds-surface-2);
}
.flow-status-dot {
  width: 7px;
  height: 7px;
  border-radius: 50%;
  background: var(--ds-primary, #4f8cff);
  animation: flow-status-pulse 1.2s ease-in-out infinite;
}
@keyframes flow-status-pulse {
  0%, 100% { opacity: 1; transform: scale(1); }
  50% { opacity: 0.35; transform: scale(0.8); }
}
.flow-status-label {
  color: var(--ds-text-dim);
}
.flow-status-node {
  font-weight: 600;
  color: var(--ds-primary, #4f8cff);
}
.flow-bar {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 6px;
  margin-bottom: 8px;
  font-size: 12px;
}
.flow-hint {
  color: var(--ds-text-dim);
}
/* 没有出口卡片时的原因说明：要显眼，否则用户以为是卡死了 */
.flow-hint-warn {
  color: var(--ds-warning);
  font-size: 11px;
  max-width: 420px;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.flow-choice {
  padding: 4px 10px;
  border: 1px solid var(--ds-border);
  border-left: 3px solid var(--ds-primary, #4f8cff);
  border-radius: var(--ds-r-sm);
  background: var(--ds-surface);
  color: inherit;
  font-size: 12px;
  cursor: pointer;
  /* 每次「新一次待选」都重播（见 useFlowEditor 的 choiceEpoch） */
  animation: flow-choice-in 240ms ease-out both;
}

/*
 * 待选进场。`both` 不能省：animation-delay 那段时间要保持在 `from` 的透明态，
 * 否则整排会先出现、再消失、再淡入 —— 闪一下比不动还难看。
 */
@keyframes flow-choice-in {
  from { opacity: 0; transform: translateX(-6px); }
  to   { opacity: 1; transform: none; }
}

/* 关掉动效的用户不要这批动画 */
@media (prefers-reduced-motion: reduce) {
  .flow-choice { animation: none; }
}
.flow-choice:hover {
  background: color-mix(in srgb, var(--ds-primary, #4f8cff) 10%, var(--ds-surface));
}
.flow-choice.t-switch_mode {
  border-left-color: var(--ds-accent);
}
/* 场景节点：和「切模式」的紫区分开 —— 两件事现在分开了，颜色也该分开 */
.flow-choice.t-scene {
  border-left-color: #12897F;
}
.flow-choice.t-send_command {
  border-left-color: var(--ds-success);
}
.flow-choice.t-prune {
  border-left-color: var(--ds-danger);
}
/* 编辑流程：钉在行首的小方块图标。和 `.flow-status` 同高，不额外撑行 */
.flow-edit {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  width: 22px;
  height: 22px;
  padding: 0;
  border: 1px solid var(--ds-border);
  border-radius: var(--ds-r-sm);
  background: transparent;
  color: var(--ds-text-dim);
  cursor: pointer;
  flex-shrink: 0;
}
.flow-edit:hover {
  color: var(--ds-primary, #4f8cff);
  border-color: var(--ds-primary, #4f8cff);
}
</style>
