/**
 * 从历史挑用例：拉某工具最近的调用参数，选一条加进当前策略。
 * 参数只读、单行展示；预期按策略 kind 给选项。
 */
<script setup lang="ts">
import { ref, onMounted } from 'vue'
import { listHistoryInputs, type Expect, type PolicyKind } from '@/api/policy'

const props = defineProps<{ kind: PolicyKind; tool: string }>()

const emit = defineEmits<{
  close: []
  add: [params: unknown, expect: Expect]
}>()

const rows = ref<unknown[]>([])
const picked = ref<number | null>(null)
const expect = ref<Expect>(props.kind === 'danger' ? 'safe' : 'pass')
const loading = ref(true)

const options: Expect[] = props.kind === 'danger' ? ['safe', 'risky'] : ['pass', 'ask', 'deny']

onMounted(async () => {
  try {
    rows.value = await listHistoryInputs(props.tool)
  } finally {
    loading.value = false
  }
})

const oneLine = (v: unknown) => JSON.stringify(v)

function submit(): void {
  if (picked.value === null) return
  emit('add', rows.value[picked.value], expect.value)
}
</script>

<template>
  <div class="picker">
    <div class="bar">
      <span class="t">从历史挑参数</span>
      <select v-model="expect" class="btn">
        <option v-for="o in options" :key="o" :value="o">{{ o }}</option>
      </select>
      <button class="btn btn-primary" :disabled="picked === null" @click="submit">✓ 加为用例</button>
      <button class="btn" @click="emit('close')">收起</button>
    </div>
    <div class="list">
      <div v-if="loading" class="empty">加载中…</div>
      <div v-else-if="rows.length === 0" class="empty">该工具暂无历史调用参数</div>
      <div
        v-for="(r, i) in rows"
        :key="i"
        class="row"
        :class="{ on: picked === i }"
        @click="picked = i"
      >{{ oneLine(r) }}</div>
    </div>
  </div>
</template>

<style scoped>
.picker {
  border: 1px solid var(--ds-border);
  border-radius: 8px;
  padding: 8px;
  margin-bottom: 8px;
}
.bar {
  display: flex;
  align-items: center;
  gap: 6px;
  margin-bottom: 6px;
}
.t {
  flex: 1;
  font-size: 12px;
  color: var(--ds-text-dim);
}
.list {
  max-height: 160px;
  overflow: auto;
}
.row {
  padding: 3px 6px;
  border-radius: 5px;
  font-family: ui-monospace, monospace;
  font-size: 11.5px;
  color: var(--ds-text-dim);
  cursor: pointer;
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}
.row.on {
  background: var(--ds-surface-2);
  color: var(--ds-text);
}
.empty {
  font-size: 12px;
  color: var(--ds-text-dim);
  padding: 4px 2px;
}
</style>
