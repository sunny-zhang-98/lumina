<script setup lang="ts">
/**
 * 结论列表 —— 对应原版 `conclusions-list.ejs`。
 * 顶部「添加结论」按钮 + 状态/标签筛选条 + 卡片列表。
 */
import { computed, onMounted, ref, watch } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import { fetchConclusions, fetchTags, type ExpConclusion } from '@/api/experience'
import { conclusionDot, truncate } from './shared'
import ConclusionModal from '@/components/goals/ConclusionModal.vue'

const route = useRoute()
const router = useRouter()

/** 状态 TAB。 */
const STATUS_TABS = [
  { value: '', label: '全部' },
  { value: 'unverified', label: '未验证' },
  { value: 'verified', label: '已验证' },
] as const

const conclusions = ref<ExpConclusion[]>([])
const tags = ref<string[]>([])
const loading = ref(false)
const error = ref('')
const conclusionModal = ref<InstanceType<typeof ConclusionModal> | null>(null)

function openNew(): void {
  conclusionModal.value?.open()
}

function openEdit(c: ExpConclusion): void {
  conclusionModal.value?.open(c)
}

const filterStatus = ref((route.query.status as string) ?? '')
const filterTag = ref('')
const filterKeyword = ref('')

/** 切状态 TAB：写回路由 query 再拉取。 */
function pickStatus(value: string): void {
  if (filterStatus.value === value) return
  filterStatus.value = value
  router.replace({ query: { ...route.query, status: value || undefined } })
  load()
}

async function load(): Promise<void> {
  loading.value = true
  error.value = ''
  try {
    conclusions.value = await fetchConclusions({
      status: filterStatus.value || undefined,
      tag: filterTag.value || undefined,
      q: filterKeyword.value.trim() || undefined,
    })
  } catch (e) {
    error.value = (e as Error).message
  } finally {
    loading.value = false
  }
}

function clearFilter(): void {
  filterStatus.value = ''
  filterTag.value = ''
  filterKeyword.value = ''
  load()
}

const hasFilter = computed(() => !!filterStatus.value || !!filterTag.value || !!filterKeyword.value)

onMounted(async () => {
  tags.value = await fetchTags().catch(() => [])
  await load()
})

watch(filterTag, load)
</script>

<template>
  <div class="page-header">
    <h1>结论</h1>
    <button class="ds-btn ds-btn--primary" @click="openNew">＋ 添加结论</button>
  </div>

  <form class="filter-bar" @submit.prevent="load">
    <el-input
      v-model="filterKeyword"
      class="search-input"
      placeholder="搜索标题/描述，回车"
      @keydown.enter="load"
    />
    <el-select v-model="filterTag" class="tag-select" placeholder="全部标签">
      <el-option label="全部标签" value="" />
      <el-option v-for="t in tags" :key="t" :label="t" :value="t" />
    </el-select>
    <button type="button" class="ds-btn ds-btn--sm" @click="load">筛选</button>
    <button v-if="hasFilter" type="button" class="ds-btn ds-btn--sm ds-btn--ghost" @click="clearFilter">
      清除
    </button>
  </form>

  <div class="tabs">
    <button
      v-for="t in STATUS_TABS"
      :key="t.value"
      type="button"
      class="tab"
      :class="{ active: filterStatus === t.value }"
      @click="pickStatus(t.value)"
    >{{ t.label }}</button>
  </div>

  <div v-if="error" class="alert alert-error">{{ error }}</div>

  <p v-if="loading" class="empty">加载中…</p>
  <p v-else-if="!conclusions.length" class="empty">暂无结论记录</p>

  <div v-else class="card-list">
    <button
      v-for="c in conclusions"
      :key="c.id"
      type="button"
      class="card-item"
      @click="openEdit(c)"
    >
      <div class="card-main">
        <span class="card-icon"><i :class="conclusionDot(c.status)" /></span>
        <div>
          <div class="card-title">{{ c.title }}</div>
          <div v-if="c.description" class="card-desc">{{ truncate(c.description) }}</div>
        </div>
      </div>
      <span v-if="c.tags.length" class="tags">{{ c.tags.join(', ') }}</span>
    </button>
  </div>

  <ConclusionModal ref="conclusionModal" @saved="load" />
</template>
