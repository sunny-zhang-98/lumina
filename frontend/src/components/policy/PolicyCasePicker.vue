<script setup lang="ts">
/**
 * 从历史挑参数：拉某工具最近的调用参数，选一条加成用例。
 */
import { onMounted, ref } from 'vue'
import { ElDialog } from 'element-plus'
import 'element-plus/es/components/dialog/style/css'
import { listToolInputs } from '@/api/items'

type Expect = 'pass' | 'ask' | 'deny' | 'safe' | 'risky'
type PolicyKind = 'danger' | 'blacklist' | 'whitelist'

const visible = defineModel<boolean>('modelValue', { default: false })

const props = defineProps<{
  kind: PolicyKind
  tool: string
}>()

const emit = defineEmits<{
  add: [params: Record<string, unknown>, expect: Expect]
}>()

const rows = ref<Record<string, unknown>[]>([])
const picked = ref<number | null>(null)
const expect = ref<Expect>(props.kind === 'danger' ? 'safe' : 'pass')
const loading = ref(true)
const empty = ref(false)

const options: Expect[] = props.kind === 'danger' ? ['safe', 'risky'] : ['pass', 'ask', 'deny']

const oneLine = (v: unknown): string => JSON.stringify(v)

async function load(): Promise<void> {
  loading.value = true
  try {
    rows.value = await listToolInputs(props.tool)
    empty.value = rows.value.length === 0
  } catch {
    empty.value = true
    rows.value = []
  } finally {
    loading.value = false
  }
}

onMounted(load)

function submit(): void {
  if (picked.value === null) return
  emit('add', rows.value[picked.value]!, expect.value)
  visible.value = false
}
</script>

<template>
  <ElDialog
    v-model="visible"
    title="从历史挑参数"
    width="720px"
    append-to-body
    destroy-on-close
    @open="load"
  >
    <div v-if="loading" class="empty">加载中…</div>
    <div v-else-if="empty" class="empty">这个工具还没有调用记录。</div>
    <div v-else class="picker">
      <div
        v-for="(r, i) in rows"
        :key="i"
        class="row"
        :class="{ on: picked === i }"
        @click="picked = i"
      >
        <code class="params" :title="oneLine(r)">{{ oneLine(r) }}</code>
      </div>
    </div>

    <template #footer>
      <div class="foot">
        <label class="lbl">预期</label>
        <select v-model="expect" class="sel">
          <option v-for="o in options" :key="o" :value="o">{{ o }}</option>
        </select>
        <button type="button" class="btn" @click="visible = false">取消</button>
        <button type="button" class="btn primary" :disabled="picked === null" @click="submit">
          加入用例
        </button>
      </div>
    </template>
  </ElDialog>
</template>

<style scoped>
.picker {
  display: flex;
  flex-direction: column;
  gap: 4px;
  max-height: 50vh;
  overflow-y: auto;
}
.row {
  padding: 6px 8px;
  border: 1px solid transparent;
  border-radius: var(--ds-r-sm);
  cursor: pointer;
}
.row:hover {
  background: var(--ds-surface-2);
}
.row.on {
  border-color: var(--ds-primary, #4f8cff);
  background: var(--ds-primary-bg);
}
.params {
  font-size: 11px;
  font-family: var(--ds-font-mono);
  color: var(--ds-text);
  display: block;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.empty {
  color: var(--ds-text-dim);
  font-size: 12px;
  padding: 12px 0;
}
.foot {
  display: flex;
  align-items: center;
  gap: 8px;
  justify-content: flex-end;
}
.lbl {
  font-size: 12px;
  color: var(--ds-text-dim);
}
.sel {
  font: inherit;
  font-size: 12px;
  padding: 3px 6px;
  border: 1px solid var(--ds-border);
  border-radius: var(--ds-r-sm);
  background: var(--ds-surface);
  color: var(--ds-text);
}
.btn {
  padding: 5px 10px;
  border: 1px solid var(--ds-border);
  border-radius: var(--ds-r-sm);
  background: var(--ds-surface);
  color: var(--ds-text);
  font-size: 12px;
  cursor: pointer;
}
.btn.primary {
  border-color: var(--ds-primary, #4f8cff);
  background: var(--ds-primary, #4f8cff);
  color: #fff;
}
.btn:disabled {
  opacity: 0.5;
  cursor: not-allowed;
}
</style>
