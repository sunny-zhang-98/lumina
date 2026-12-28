/**
 * 「可执行目标」列表 —— 跨层平铺，把所有层里现在能动手的目标排成一张清单。
 *
 * 数据来自 `GET /api/exp/goals/ready`（判定在后端 goal/ready.rs）。
 * 排序用多因子加权分（重要度 / 紧急度 / 预期价值 / 难度），权重可调并记住。
 */
<script setup lang="ts">
import { computed, onMounted, ref, watch } from 'vue'
import {
  getReadyGoals,
  type BlockedGoalItem,
  type ExpGoal,
  type GoalReadyReport,
  type ReadyGoalItem,
} from '@/api/experience-graph'
import LevelBlocks from '@/views/experience/LevelBlocks.vue'
import { GOAL_STATUS_COLOR } from '@/views/experience/shared'

const emit = defineEmits<{ pick: [goal: ExpGoal] }>()

// ── 数据 ──────────────────────────────────────────────────────────────────
const report = ref<GoalReadyReport>({ ready: [], blocked: [] })
const loading = ref(false)
const error = ref('')

async function load(): Promise<void> {
  loading.value = true
  error.value = ''
  try {
    report.value = await getReadyGoals()
  } catch (e) {
    error.value = (e as Error).message
  } finally {
    loading.value = false
  }
}
onMounted(load)

// ── 排序权重 ──────────────────────────────────────────────────────────────
/** 四个因子：重要度、紧急度、预期价值、容易度（= 5 - 难度）。 */
interface Weights {
  importance: number
  urgency: number
  value: number
  ease: number
}

const PRESETS: { key: string; label: string; w: Weights }[] = [
  { key: 'balance', label: '均衡', w: { importance: 3, urgency: 3, value: 1, ease: 1 } },
  { key: 'importance', label: '重要度优先', w: { importance: 6, urgency: 1, value: 1, ease: 1 } },
  { key: 'urgency', label: '紧急度优先', w: { importance: 1, urgency: 6, value: 1, ease: 1 } },
  { key: 'value', label: '价值优先', w: { importance: 1, urgency: 1, value: 6, ease: 1 } },
  { key: 'ease', label: '最容易上手', w: { importance: 1, urgency: 1, value: 1, ease: 6 } },
  { key: 'custom', label: '自定义', w: { importance: 3, urgency: 3, value: 1, ease: 1 } },
]

const WEIGHT_KEY = 'exp.goalReady.weights'
const DEFAULTS: Weights = { importance: 3, urgency: 3, value: 1, ease: 1 }
const sortMode = ref('balance')
const weights = ref<Weights>({ ...DEFAULTS })
const showWeights = ref(false)

/** 从 localStorage 恢复上次的权重与预设。 */
function restoreWeights(): void {
  try {
    const raw = localStorage.getItem(WEIGHT_KEY)
    if (!raw) return
    const saved = JSON.parse(raw) as { mode?: string; w?: Partial<Weights> }
    if (saved.mode) sortMode.value = saved.mode
    weights.value = { ...DEFAULTS, ...(saved.w ?? {}) }
  } catch {
    /* 存的东西坏了就用默认值，不影响使用 */
  }
}
restoreWeights()

watch(
  [sortMode, weights],
  () => {
    try {
      localStorage.setItem(
        WEIGHT_KEY,
        JSON.stringify({ mode: sortMode.value, w: weights.value }),
      )
    } catch {
      /* 隐私模式下写不进去，忽略 */
    }
  },
  { deep: true },
)

/** 换预设 → 直接套用那套权重；动滑块 → 切到「自定义」。 */
function applyPreset(key: string): void {
  sortMode.value = key
  const p = PRESETS.find((x) => x.key === key)
  if (p && key !== 'custom') weights.value = { ...p.w }
  else if (key === 'custom') weights.value = { ...DEFAULTS }
}
function onWeightInput(): void {
  sortMode.value = 'custom'
}

// ── 过滤 + 打分 ────────────────────────────────────────────────────────────
const keyword = ref('')
const tab = ref<'ready' | 'blocked'>('ready')

const maxValue = computed(() => {
  let m = 0
  for (const g of report.value.ready) m = Math.max(m, g.goal.expected_value)
  return m
})

/** 加权分：四个因子统一到 0-5 量纲后乘权重相加。 */
function scoreOf(g: ExpGoal): number {
  const imp = g.importance ?? 0
  const urg = g.urgency ?? 0
  const val = maxValue.value > 0 ? (g.expected_value / maxValue.value) * 5 : 0
  const ease = 5 - (g.difficulty ?? 0)
  const w = weights.value
  return imp * w.importance + urg * w.urgency + val * w.value + ease * w.ease
}

function match(g: ExpGoal): boolean {
  const kw = keyword.value.trim().toLowerCase()
  if (!kw) return true
  return (
    g.title.toLowerCase().includes(kw) || g.description.toLowerCase().includes(kw)
  )
}

/** 可执行项：打分降序，同分比最近更新。 */
const readyList = computed<ReadyGoalItem[]>(() =>
  report.value.ready
    .filter((r) => match(r.goal))
    .sort(
      (a, b) =>
        scoreOf(b.goal) - scoreOf(a.goal) || b.goal.updated_at.localeCompare(a.goal.updated_at),
    ),
)

/** 阻塞项：也是打分降序（分高的更值得先解阻塞）。 */
const blockedList = computed<BlockedGoalItem[]>(() =>
  report.value.blocked
    .filter((b) => match(b.goal))
    .sort(
      (a, b) =>
        scoreOf(b.goal) - scoreOf(a.goal) || b.goal.updated_at.localeCompare(a.goal.updated_at),
    ),
)

/** 祖先面包屑文本，如「大目标 › 中目标」。 */
function crumbText(ancestors: { title: string }[]): string {
  return ancestors.map((a) => a.title).join(' › ')
}

defineExpose({ reload: load })
</script>

<template>
  <div class="goal-list-wrap ready-wrap">
    <form class="filter-bar" @submit.prevent>
      <el-input v-model="keyword" class="search-input" placeholder="搜索标题/描述" />
      <el-select :model-value="sortMode" class="sort-select" @change="applyPreset">
        <el-option v-for="p in PRESETS" :key="p.key" :label="p.label" :value="p.key" />
      </el-select>
      <button type="button" class="ds-btn ds-btn--ghost" @click="showWeights = !showWeights">
        权重
      </button>
      <button type="button" class="ds-btn ds-btn--ghost" :disabled="loading" @click="load">
        {{ loading ? '刷新中…' : '刷新' }}
      </button>
    </form>

    <div v-if="showWeights" class="weight-panel">
      <label>
        重要度
        <input v-model.number="weights.importance" type="number" min="0" max="10" @input="onWeightInput" />
      </label>
      <label>
        紧急度
        <input v-model.number="weights.urgency" type="number" min="0" max="10" @input="onWeightInput" />
      </label>
      <label>
        预期价值
        <input v-model.number="weights.value" type="number" min="0" max="10" @input="onWeightInput" />
      </label>
      <label>
        容易度（5-难度）
        <input v-model.number="weights.ease" type="number" min="0" max="10" @input="onWeightInput" />
      </label>
    </div>

    <div v-if="error" class="alert alert-error">{{ error }}</div>

    <div class="tabs">
      <button
        type="button"
        class="tab"
        :class="{ active: tab === 'ready' }"
        @click="tab = 'ready'"
      >现在可以动手（{{ readyList.length }}）</button>
      <button
        type="button"
        class="tab"
        :class="{ active: tab === 'blocked' }"
        @click="tab = 'blocked'"
      >阻塞中（{{ blockedList.length }}）</button>
    </div>

    <!-- 可执行 -->
    <template v-if="tab === 'ready'">
      <p v-if="!readyList.length" class="empty">没有可以动手的目标 —— 要么都做完了，要么都被卡着</p>
      <div v-else class="card-list">
        <button
          v-for="r in readyList"
          :key="r.goal.id"
          type="button"
          class="card-item card-item-goal"
          :style="{
            borderLeft: `4px solid ${GOAL_STATUS_COLOR[r.goal.status] ?? 'var(--ds-text-dim)'}`,
          }"
          @click="emit('pick', r.goal)"
        >
          <div class="card-main">
            <div class="ready-text">
              <div v-if="r.ancestors.length" class="ready-crumb">
                {{ crumbText(r.ancestors) }} ›
              </div>
              <div class="card-title">
                {{ r.goal.title }}
                <span v-if="r.finish_only" class="tags finish-tag">收尾</span>
              </div>
              <div v-if="r.goal.description" class="card-desc">
                {{ r.goal.description.slice(0, 60) }}
              </div>
            </div>
          </div>
          <LevelBlocks
            class="level-badges"
            :urgency="r.goal.urgency"
            :importance="r.goal.importance"
            :difficulty="r.goal.difficulty"
          />
        </button>
      </div>
    </template>

    <!-- 阻塞 -->
    <template v-else>
      <p v-if="!blockedList.length" class="empty">没有阻塞中的目标</p>
      <div v-else class="card-list">
        <button
          v-for="b in blockedList"
          :key="b.goal.id"
          type="button"
          class="card-item card-item-goal"
          :style="{
            borderLeft: `4px solid ${GOAL_STATUS_COLOR[b.goal.status] ?? 'var(--ds-text-dim)'}`,
          }"
          @click="emit('pick', b.goal)"
        >
          <div class="card-main">
            <div class="ready-text">
              <div v-if="b.ancestors.length" class="ready-crumb">
                {{ crumbText(b.ancestors) }} ›
              </div>
              <div class="card-title">{{ b.goal.title }}</div>
              <div v-if="b.missing_deps.length" class="block-reason">
                还差依赖：{{ crumbText(b.missing_deps) }}
              </div>
              <div v-if="b.pending_children.length" class="block-reason">
                子目标未完成：{{ crumbText(b.pending_children) }}
              </div>
            </div>
          </div>
          <LevelBlocks
            class="level-badges"
            :urgency="b.goal.urgency"
            :importance="b.goal.importance"
            :difficulty="b.goal.difficulty"
          />
        </button>
      </div>
    </template>
  </div>
</template>

<style scoped>
.ready-text {
  min-width: 0;
}
.ready-crumb {
  font-size: 0.75rem;
  color: var(--ds-text-dim);
}
.finish-tag {
  margin-left: 0.35rem;
  background: var(--ds-success);
  color: var(--ds-surface);
}
.block-reason {
  font-size: 0.78rem;
  color: var(--ds-text-soft);
  margin-top: 0.1rem;
}
.weight-panel {
  display: flex;
  flex-wrap: wrap;
  gap: 0.75rem;
  margin-bottom: 0.75rem;
  padding: 0.6rem 0.75rem;
  border: 1px solid var(--ds-border);
  border-radius: var(--ds-r-md);
  font-size: 0.8rem;
  color: var(--ds-text-soft);
}
.weight-panel label {
  display: flex;
  align-items: center;
  gap: 0.35rem;
}
.weight-panel input {
  width: 3.5rem;
}
</style>
