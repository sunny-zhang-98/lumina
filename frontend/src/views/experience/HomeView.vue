<script setup lang="ts">
/**
 * 经验首页 —— 对应原版 `home.ejs`。
 * hero 标语 + 统计卡 + 快捷按钮 + 左右两栏「最近目标 / 最近结论」。
 */
import { onMounted, ref } from 'vue'
import { RouterLink } from 'vue-router'
import {
  fetchRecent,
  fetchStats,
  type ExpConclusion,
  type ExpGoalLike,
  type ExpStats,
} from '@/api/experience'
import { conclusionDot, goalDot } from './shared'
import GoalModal from '@/components/goals/GoalModal.vue'
import ConclusionModal from '@/components/goals/ConclusionModal.vue'

const stats = ref<ExpStats | null>(null)
const recentGoals = ref<ExpGoalLike[]>([])
const recentConclusions = ref<ExpConclusion[]>([])
const error = ref('')

const goalModal = ref<InstanceType<typeof GoalModal> | null>(null)
const conclusionModal = ref<InstanceType<typeof ConclusionModal> | null>(null)

/** 弹窗保存后刷新统计/最近列表。 */
async function reload(): Promise<void> {
  try {
    const [s, r] = await Promise.all([fetchStats(), fetchRecent()])
    stats.value = s
    recentGoals.value = r.goals
    recentConclusions.value = r.conclusions
  } catch (e) {
    error.value = (e as Error).message
  }
}

onMounted(reload)
</script>

<template>
  <div class="hero">
    <h1>人类经验系统外挂</h1>
    <p>大脑随机思考，知道不等于做到。让系统帮你记住经验，在需要时精准提醒。</p>
  </div>

  <div v-if="error" class="alert alert-error">加载失败：{{ error }}</div>

  <div v-if="stats" class="stats-grid">
    <div class="stat-card">
      <div class="stat-num">{{ stats.total_goals }}</div>
      <div class="stat-label">目标</div>
      <div class="stat-detail">
        <i class="status-dot status-open" />{{ stats.open_goals }} 未开始 &nbsp;
        <i class="status-dot status-doing" />{{ stats.doing_goals }} 进行中 &nbsp;
        <i class="status-dot status-done" />{{ stats.done_goals }} 完成
      </div>
    </div>
    <div class="stat-card">
      <div class="stat-num">{{ stats.total_conclusions }}</div>
      <div class="stat-label">结论</div>
      <div class="stat-detail">
        <i class="status-dot status-verified" />{{ stats.verified_conclusions }} 已验证 &nbsp;
        <i class="status-dot status-unverified" />{{ stats.unverified_conclusions }} 未验证
      </div>
    </div>
  </div>

  <div class="quick-actions">
    <RouterLink to="/experience/ideas" class="ds-btn ds-btn--primary">＋ 新灵感</RouterLink>
    <button class="ds-btn ds-btn--primary" @click="goalModal?.open()">＋ 新目标</button>
    <button class="ds-btn ds-btn--primary" @click="conclusionModal?.open()">＋ 添加结论</button>
  </div>

  <div class="two-col">
    <div class="col">
      <h2>最近目标</h2>
      <div v-if="recentGoals.length" class="card-list">
        <RouterLink
          v-for="g in recentGoals"
          :key="g.id"
          to="/experience/goals"
          class="card-item"
        >
          <span><i :class="goalDot(g.status)" /> {{ g.title }}</span>
        </RouterLink>
      </div>
      <p v-else class="empty">暂无目标，<a href="#" @click.prevent="goalModal?.open()">建立第一个</a></p>
    </div>

    <div class="col">
      <h2>最近结论</h2>
      <div v-if="recentConclusions.length" class="card-list">
        <RouterLink
          v-for="c in recentConclusions"
          :key="c.id"
          :to="`/experience/conclusions/${c.id}`"
          class="card-item"
        >
          <span><i :class="conclusionDot(c.status)" /> {{ c.title }}</span>
          <span v-if="c.tags.length" class="tags">{{ c.tags.join(', ') }}</span>
        </RouterLink>
      </div>
      <p v-else class="empty">暂无结论，<a href="#" @click.prevent="conclusionModal?.open()">添加第一个</a></p>
    </div>
  </div>

  <GoalModal ref="goalModal" @saved="reload" />
  <ConclusionModal ref="conclusionModal" @saved="reload" />
</template>
