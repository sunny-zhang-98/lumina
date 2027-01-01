<script setup lang="ts">
/**
 * 场景资源规则编辑器（v-model: ResourceRule[]）。
 *
 * 每条规则：match（一行一个 glob）/ access（空=全部）/ mode（四档）/ reason。
 * 用「摘要行 + 展开编辑」：折叠时一行看全，点开展开。
 * 拖动左侧 ⋮⋮ 手柄可调整顺序。
 */
import { onBeforeUnmount, onMounted, ref, watch } from 'vue'
import Sortable from 'sortablejs'
import type { ResourceAccess, ResourceMode, ResourceRule } from '@/api/sop'

const rules = defineModel<ResourceRule[]>({ default: () => [] })
const resourceDefault = defineModel<ResourceMode>('resourceDefault', { default: 'ask' })

const MODE_LABELS: Record<ResourceMode, string> = {
  allow: '放行',
  ask: '询问',
  risky: '危险',
  deny: '拒绝',
}
const MODE_ORDER: ResourceMode[] = ['allow', 'ask', 'risky', 'deny']
const ACCESS_LABELS: Record<ResourceAccess, string> = {
  read: '读',
  create: '新建',
  update: '改',
  delete: '删',
}
const ACCESS_ORDER: ResourceAccess[] = ['read', 'create', 'update', 'delete']

type Row = ResourceRule & { uid: string }

function genUid(): string {
  return typeof crypto !== 'undefined' && crypto.randomUUID
    ? crypto.randomUUID()
    : Math.random().toString(36).slice(2)
}

const rows = ref<Row[]>([])
let syncing = false

function sameRule(a: ResourceRule, b: ResourceRule): boolean {
  return (
    a.mode === b.mode &&
    a.reason === b.reason &&
    a.match.length === b.match.length &&
    a.match.every((v, i) => v === b.match[i]) &&
    a.access.length === b.access.length &&
    a.access.every((v, i) => v === b.access[i])
  )
}

watch(
  rules,
  (v) => {
    syncing = false
    const incoming = v ?? []
    const cur = rows.value
    const inSync =
      cur.length === incoming.length && cur.every((r, i) => sameRule(r, incoming[i]!))
    if (inSync) return
    rows.value = incoming.map((r, i) => ({
      ...r,
      uid: cur.length === incoming.length ? (cur[i]?.uid ?? genUid()) : genUid(),
    }))
  },
  { immediate: true },
)

/** 本地修改后写回 v-model（剔除 uid）。 */
function apply(next: Row[]): void {
  rows.value = next
  syncing = true
  rules.value = next.map(({ uid: _uid, ...r }) => r)
}

const expanded = ref<Set<string>>(new Set())

function toggle(uid: string): void {
  const s = new Set(expanded.value)
  if (s.has(uid)) s.delete(uid)
  else s.add(uid)
  expanded.value = s
}

function add(): void {
  const row: Row = { match: [], access: [], mode: 'ask', reason: '', uid: genUid() }
  apply([...rows.value, row])
  expanded.value = new Set(expanded.value).add(row.uid)
}

function remove(uid: string): void {
  apply(rows.value.filter((r) => r.uid !== uid))
  const s = new Set(expanded.value)
  s.delete(uid)
  expanded.value = s
}

function updateRow(uid: string, patch: Partial<ResourceRule>): void {
  apply(rows.value.map((r) => (r.uid === uid ? { ...r, ...patch } : r)))
}

function setMatchText(uid: string, text: string): void {
  const arr = text
    .split('\n')
    .map((s) => s.trim())
    .filter((s) => s.length > 0)
  updateRow(uid, { match: arr })
}

function matchText(r: ResourceRule): string {
  return r.match.join('\n')
}

function summary(r: ResourceRule): string {
  return r.match.join(', ') || '（无匹配）'
}

const listEl = ref<HTMLElement | null>(null)
let sortable: Sortable | null = null

onMounted(() => {
  if (!listEl.value) return
  sortable = Sortable.create(listEl.value, {
    handle: '.re-drag',
    animation: 150,
    ghostClass: 're-item--ghost',
    onEnd: ({ oldIndex, newIndex }) => {
      if (oldIndex == null || newIndex == null || oldIndex === newIndex) return
      const next = [...rows.value]
      const [moved] = next.splice(oldIndex, 1)
      if (!moved) return
      next.splice(newIndex, 0, moved)
      apply(next)
    },
  })
})

onBeforeUnmount(() => {
  sortable?.destroy()
  sortable = null
})
</script>

<template>
  <div class="re-root">
    <div class="re-head">
      <span class="re-title">资源规则（{{ rows.length }}）</span>
      <el-button size="small" type="primary" @click="add">＋ 加一条</el-button>
    </div>

    <div class="re-default">
      <span class="re-default-label">都没命中时</span>
      <el-select v-model="resourceDefault" size="small" class="re-default-select">
        <el-option v-for="m in MODE_ORDER" :key="m" :label="MODE_LABELS[m]" :value="m" />
      </el-select>
      <span class="re-default-hint">规则自上而下，第一条命中生效</span>
    </div>

    <div v-if="!rows.length" class="re-empty">还没有资源规则</div>

    <div ref="listEl" class="re-list">
      <div v-for="r in rows" :key="r.uid" class="re-item" :data-uid="r.uid">
        <div class="re-summary" @click="toggle(r.uid)">
          <span class="re-drag" title="拖动排序" @click.stop>⋮⋮</span>
          <span class="re-match">{{ summary(r) }}</span>
          <span class="re-tag re-tag-access">
            {{ r.access.length ? r.access.map((a) => ACCESS_LABELS[a]).join('/') : '全部操作' }}
          </span>
          <span class="re-tag" :class="`re-mode--${r.mode}`">{{ MODE_LABELS[r.mode] }}</span>
          <el-button size="small" link type="danger" @click.stop="remove(r.uid)">删除</el-button>
        </div>

        <div v-if="expanded.has(r.uid)" class="re-body">
          <div class="re-row">
            <label class="re-label">匹配</label>
            <el-input
              type="textarea"
              :rows="2"
              :model-value="matchText(r)"
              placeholder="一行一个 glob，如 doc/**"
              @update:model-value="(v: string) => setMatchText(r.uid, v)"
            />
          </div>
          <div class="re-hint">一行一个 glob，如 <code>doc/**</code>；<code>!</code> 开头表示排除</div>
          <div class="re-row">
            <label class="re-label">操作</label>
            <el-select
              :model-value="r.access"
              multiple
              placeholder="空 = 全部"
              class="re-grow"
              @update:model-value="(v: ResourceAccess[]) => updateRow(r.uid, { access: v })"
            >
              <el-option v-for="a in ACCESS_ORDER" :key="a" :label="ACCESS_LABELS[a]" :value="a" />
            </el-select>
          </div>
          <div class="re-row">
            <label class="re-label">处理</label>
            <el-select
              :model-value="r.mode"
              class="re-grow"
              @update:model-value="(v: ResourceMode) => updateRow(r.uid, { mode: v })"
            >
              <el-option v-for="m in MODE_ORDER" :key="m" :label="MODE_LABELS[m]" :value="m" />
            </el-select>
          </div>
          <div class="re-row">
            <label class="re-label">说明</label>
            <el-input
              :model-value="r.reason"
              placeholder="命中时给人看的原因"
              @update:model-value="(v: string) => updateRow(r.uid, { reason: v })"
            />
          </div>
        </div>
      </div>
    </div>
  </div>
</template>

<style scoped>
.re-root {
  display: flex;
  flex-direction: column;
  gap: 8px;
}
.re-head {
  display: flex;
  align-items: center;
  gap: 8px;
}
.re-title {
  font-size: 12px;
  font-weight: 600;
  color: var(--ds-text-dim);
}
.re-empty {
  font-size: 12px;
  color: var(--ds-text-dim);
}
.re-default {
  display: flex;
  align-items: center;
  gap: 6px;
  font-size: 12px;
  color: var(--ds-text-dim);
}
.re-default-select {
  width: 88px;
}
.re-default-hint {
  color: var(--ds-text-dim);
  opacity: 0.8;
}
.re-list {
  display: flex;
  flex-direction: column;
  gap: 8px;
}
.re-item {
  border: 1px solid var(--ds-border);
  border-radius: var(--ds-r-sm);
  background: var(--ds-surface);
}
.re-item--ghost {
  opacity: 0.4;
}
.re-summary {
  display: flex;
  align-items: center;
  gap: 8px;
  padding: 6px 8px;
  cursor: pointer;
}
.re-drag {
  flex: none;
  color: var(--ds-text-dim);
  cursor: grab;
  user-select: none;
  font-size: 12px;
  line-height: 1;
}
.re-match {
  flex: 1;
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  font-size: 12px;
  color: var(--ds-text);
}
.re-tag {
  font-size: 11px;
  padding: 1px 6px;
  border-radius: var(--ds-r-sm);
  background: var(--ds-overlay-soft);
  color: var(--ds-text-dim);
}
.re-mode--deny {
  background: #fee2e2;
  color: #b91c1c;
}
.re-mode--risky {
  background: #ffedd5;
  color: #c2410c;
}
.re-mode--ask {
  background: #fef9c3;
  color: #a16207;
}
.re-body {
  display: flex;
  flex-direction: column;
  gap: 6px;
  padding: 8px;
  border-top: 1px solid var(--ds-border);
}
.re-row {
  display: flex;
  align-items: center;
  gap: 8px;
}
.re-label {
  flex: 0 0 40px;
  font-size: 12px;
  color: var(--ds-text-dim);
}
.re-grow {
  flex: 1;
}
.re-hint {
  font-size: 11px;
  color: var(--ds-text-dim);
  padding-left: 48px;
}
</style>
