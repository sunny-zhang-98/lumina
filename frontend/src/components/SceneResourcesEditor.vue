<script setup lang="ts">
/**
 * 场景资源规则编辑器（v-model: ResourceRule[]）。
 *
 * 每条规则：match（一行一个 glob）/ access（空=全部）/ mode（四档）/ reason。
 * 用「摘要行 + 展开编辑」：折叠时一行看全，点开展开。
 */
import { computed, ref } from 'vue'
import type { ResourceAccess, ResourceMode, ResourceRule } from '@/api/sop'

const rules = defineModel<ResourceRule[]>({ default: () => [] })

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

const expanded = ref<Set<number>>(new Set())

function toggle(i: number): void {
  const s = new Set(expanded.value)
  if (s.has(i)) s.delete(i)
  else s.add(i)
  expanded.value = s
}

function add(): void {
  const next: ResourceRule = { match: [], access: [], mode: 'ask', reason: '' }
  rules.value = [...rules.value, next]
  expanded.value = new Set(expanded.value).add(rules.value.length - 1)
}

function remove(i: number): void {
  rules.value = rules.value.filter((_, j) => j !== i)
  const s = new Set<number>()
  for (const k of expanded.value) {
    if (k < i) s.add(k)
    else if (k > i) s.add(k - 1)
  }
  expanded.value = s
}

function setMatchText(i: number, text: string): void {
  const arr = text
    .split('\n')
    .map((s) => s.trim())
    .filter((s) => s.length > 0)
  update(i, { match: arr })
}

function matchText(r: ResourceRule): string {
  return r.match.join('\n')
}

function update(i: number, patch: Partial<ResourceRule>): void {
  const next = [...rules.value]
  next[i] = { ...next[i]!, ...patch }
  rules.value = next
}

const summary = computed(() => (r: ResourceRule) => r.match.join(', ') || '（无匹配）')
</script>

<template>
  <div class="re-root">
    <div class="re-head">
      <span class="re-title">资源规则（{{ rules.length }}）</span>
      <el-button size="small" type="primary" @click="add">＋ 加一条</el-button>
    </div>

    <div v-if="!rules.length" class="re-empty">还没有资源规则</div>

    <div v-for="(r, i) in rules" :key="i" class="re-item">
      <div class="re-summary" @click="toggle(i)">
        <span class="re-match">{{ summary(r) }}</span>
        <span class="re-tag re-tag-access">
          {{ r.access.length ? r.access.map((a) => ACCESS_LABELS[a]).join('/') : '全部操作' }}
        </span>
        <span class="re-tag" :class="`re-mode--${r.mode}`">{{ MODE_LABELS[r.mode] }}</span>
        <el-button size="small" link type="danger" @click.stop="remove(i)">删除</el-button>
      </div>

      <div v-if="expanded.has(i)" class="re-body">
        <div class="re-row">
          <label class="re-label">匹配</label>
          <el-input
            type="textarea"
            :rows="2"
            :model-value="matchText(r)"
            placeholder="一行一个 glob，如 doc/**"
            @update:model-value="(v: string) => setMatchText(i, v)"
          />
        </div>
        <div class="re-row">
          <label class="re-label">操作</label>
          <el-select
            :model-value="r.access"
            multiple
            placeholder="空 = 全部"
            class="re-grow"
            @update:model-value="(v: ResourceAccess[]) => update(i, { access: v })"
          >
            <el-option v-for="a in ACCESS_ORDER" :key="a" :label="ACCESS_LABELS[a]" :value="a" />
          </el-select>
        </div>
        <div class="re-row">
          <label class="re-label">处理</label>
          <el-select
            :model-value="r.mode"
            class="re-grow"
            @update:model-value="(v: ResourceMode) => update(i, { mode: v })"
          >
            <el-option v-for="m in MODE_ORDER" :key="m" :label="MODE_LABELS[m]" :value="m" />
          </el-select>
        </div>
        <div class="re-row">
          <label class="re-label">说明</label>
          <el-input
            :model-value="r.reason"
            placeholder="命中时给人看的原因"
            @update:model-value="(v: string) => update(i, { reason: v })"
          />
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
.re-item {
  border: 1px solid var(--ds-border);
  border-radius: var(--ds-r-sm);
  background: var(--ds-surface);
}
.re-summary {
  display: flex;
  align-items: center;
  gap: 8px;
  padding: 6px 8px;
  cursor: pointer;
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
</style>
