<script setup lang="ts">
/**
 * 用例表：列出某策略的全部用例，支持就地改预期、删除。
 * 参数（params）只读展示成单行 JSON —— 改参数没有实际意义，要改就删了重加。
 */
import { computed } from 'vue'
import type { Expect, PolicyCase, PolicyKind } from '@/api/policy'

const props = defineProps<{
  cases: PolicyCase[]
  kind: PolicyKind
  /** 最近一次跑测试的结果：case_id → 是否通过（没有就是还没跑） */
  resultMap: Record<string, boolean>
}>()

const emit = defineEmits<{
  update: [caseId: string, expect: Expect]
  remove: [caseId: string]
}>()

const options = computed<Expect[]>(() =>
  props.kind === 'danger' ? ['safe', 'risky'] : ['pass', 'ask', 'deny'],
)

const oneLine = (v: unknown) => JSON.stringify(v)
</script>

<template>
  <div class="case-table">
    <div v-if="props.cases.length === 0" class="empty">还没有用例</div>
    <div v-for="c in props.cases" :key="c.id" class="case-row">
      <span
        class="mark"
        :class="{ ok: props.resultMap[c.id] === true, bad: props.resultMap[c.id] === false }"
        >{{ props.resultMap[c.id] === undefined ? '·' : props.resultMap[c.id] ? '✓' : '✕' }}</span
      >
      <code class="params" :title="oneLine(c.params)">{{ oneLine(c.params) }}</code>
      <select
        class="expect"
        :value="c.expect"
        @change="emit('update', c.id, ($event.target as HTMLSelectElement).value as Expect)"
      >
        <option v-for="o in options" :key="o" :value="o">{{ o }}</option>
      </select>
      <button class="btn btn-ghost del" title="删除用例" @click="emit('remove', c.id)">✕</button>
    </div>
  </div>
</template>

<style scoped>
.case-table {
  display: flex;
  flex-direction: column;
  gap: 4px;
}
.empty {
  color: var(--ds-text-dim);
  font-size: 12px;
  padding: 6px 2px;
}
.case-row {
  display: flex;
  align-items: center;
  gap: 8px;
  padding: 3px 4px;
  border-radius: 6px;
  background: var(--ds-surface-2);
}
.mark {
  width: 14px;
  text-align: center;
  color: var(--ds-text-dim);
}
.mark.ok {
  color: #3fb950;
}
.mark.bad {
  color: #f85149;
}
.params {
  flex: 1;
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  font-size: 11.5px;
  color: var(--ds-text-dim);
}
.expect {
  font-size: 12px;
  padding: 1px 4px;
  border-radius: 5px;
  border: 1px solid var(--ds-border);
  background: var(--ds-surface);
  color: var(--ds-text);
}
.del {
  padding: 0 4px;
  font-size: 12px;
}
</style>
