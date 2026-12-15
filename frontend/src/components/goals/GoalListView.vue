/**
 * 当前层目标的列表视图 —— 目标图的「列表模式」。
 *
 * 只处理调用方传进来的这一层目标：本地搜索 / 状态 TAB / 排序，点卡片开编辑弹窗。
 */
<script setup lang="ts">
import { computed, ref } from 'vue'
import type { ExpGoal } from '@/api/experience-graph'
import LevelBlocks from '@/views/experience/LevelBlocks.vue'
import { GOAL_STATUS_COLOR } from '@/views/experience/shared'

const props = defineProps<{ goals: ExpGoal[] }>()
const emit = defineEmits<{ pick: [goal: ExpGoal] }>()

type SortKey = 'urgency' | 'importance' | 'difficulty' | 'updated'
const sortBy = ref<SortKey>('urgency')

/** 状态 TAB：空 = 全部。 */
const STATUS_TABS = [
  { value: '', label: '全部' },
  { value: 'open', label: '未开始' },
  { value: 'doing', label: '进行中' },
  { value: 'done', label: '已完成' },
  { value: 'dropped', label: '已放弃' },
  { value: 'planned', label: '计划中' },
] as const
const filterStatus = ref('')
const keyword = ref('')

/** 状态色（与目标节点同一套，定义在 shared.ts） */

/** 过滤 → 排序。 */
const sorted = computed(() => {
  const kw = keyword.value.trim().toLowerCase()
  const list = props.goals.filter(
    (g) =>
      (!filterStatus.value || g.status === filterStatus.value) &&
      (!kw ||
        g.title.toLowerCase().includes(kw) ||
        g.description.toLowerCase().includes(kw)),
  )
  if (sortBy.value === 'updated') {
    list.sort((a, b) => b.updated_at.localeCompare(a.updated_at))
  } else {
    const key = sortBy.value
    list.sort((a, b) => (b[key] ?? 0) - (a[key] ?? 0) || b.updated_at.localeCompare(a.updated_at))
  }
  return list
})
</script>

<template>
  <div class="goal-list-wrap goal-list-status">
    <form class="filter-bar" @submit.prevent>
      <el-input v-model="keyword" class="search-input" placeholder="搜索标题/描述" />
      <el-select v-model="sortBy" class="sort-select">
        <el-option label="紧急度" value="urgency" />
        <el-option label="重要度" value="importance" />
        <el-option label="难度" value="difficulty" />
        <el-option label="最近更新" value="updated" />
      </el-select>
    </form>

    <div class="tabs">
      <button
        v-for="t in STATUS_TABS"
        :key="t.value"
        type="button"
        class="tab"
        :class="{ active: filterStatus === t.value }"
        @click="filterStatus = t.value"
      >{{ t.label }}</button>
    </div>

    <p v-if="!sorted.length" class="empty">这一层没有匹配的目标</p>
    <div v-else class="card-list">
      <button
        v-for="g in sorted"
        :key="g.id"
        type="button"
        class="card-item card-item-goal"
        :style="{ borderLeft: `4px solid ${GOAL_STATUS_COLOR[g.status] ?? 'var(--ds-text-dim)'}` }"
        @click="emit('pick', g)"
      >
        <div class="card-main">
          <div>
            <div class="card-title">{{ g.title }}</div>
            <div v-if="g.description" class="card-desc">{{ g.description.slice(0, 60) }}</div>
          </div>
        </div>
        <LevelBlocks
          class="level-badges"
          :urgency="g.urgency"
          :importance="g.importance"
          :difficulty="g.difficulty"
        />
      </button>
    </div>
  </div>
</template>
