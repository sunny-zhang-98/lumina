<script setup lang="ts">
/**
 * 策略用例表（包形态）：就地改 expect / 删除 / 追加。
 * 用例身份是数组下标（包里的 case 没有 id）。
 */
import { computed } from 'vue'

type Expect = 'pass' | 'ask' | 'deny' | 'safe' | 'risky'
type PolicyKind = 'danger' | 'blacklist' | 'whitelist'

export interface PolicyCase {
  params: Record<string, unknown>
  expect: string
}

const props = defineProps<{
  cases: PolicyCase[]
  kind: PolicyKind
}>()

const emit = defineEmits<{
  update: [index: number, expect: Expect]
  remove: [index: number]
  add: []
}>()

const options = computed<Expect[]>(() =>
  props.kind === 'danger' ? ['safe', 'risky'] : ['pass', 'ask', 'deny'],
)

const oneLine = (v: unknown): string => JSON.stringify(v)
</script>

<template>
  <div class="case-table">
    <div v-if="props.cases.length === 0" class="empty">还没有用例</div>
    <div v-for="(c, i) in props.cases" :key="i" class="case-row">
      <code class="params" :title="oneLine(c.params)">{{ oneLine(c.params) }}</code>
      <select
        class="expect"
        :value="c.expect"
        @change="emit('update', i, ($event.target as HTMLSelectElement).value as Expect)"
      >
        <option v-for="o in options" :key="o" :value="o">{{ o }}</option>
      </select>
      <button class="btn btn-ghost del" title="删除用例" @click="emit('remove', i)">✕</button>
    </div>
    <button type="button" class="btn add" @click="emit('add')">＋ 加一条用例</button>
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
  gap: 6px;
}
.params {
  flex: 1;
  min-width: 0;
  font-size: 11px;
  font-family: var(--ds-font-mono);
  color: var(--ds-text-dim);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.expect {
  font: inherit;
  font-size: 12px;
  padding: 2px 4px;
  border: 1px solid var(--ds-border);
  border-radius: var(--ds-r-sm);
  background: var(--ds-surface);
  color: var(--ds-text);
}
.btn {
  padding: 3px 8px;
  border: 1px solid var(--ds-border);
  border-radius: var(--ds-r-sm);
  background: var(--ds-surface);
  color: var(--ds-text);
  font-size: 12px;
  cursor: pointer;
}
.btn-ghost {
  border-color: transparent;
  background: transparent;
}
.del {
  color: var(--ds-danger);
}
.add {
  align-self: flex-start;
  border-style: dashed;
  color: var(--ds-text-dim);
}
</style>
