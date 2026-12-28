<script setup lang="ts">
/**
 * 结论详情 —— 对应原版 `conclusion-show.ejs`。
 * 验证/取消验证 + 编辑/删除 + 信息卡 + 所属目标。
 */
import { computed, onMounted, ref } from 'vue'
import { useRouter, useRoute } from 'vue-router'
import {
  deleteConclusion,
  fetchConclusionDetail,
  setConclusionStatus,
  type ExpConclusion,
  type ExpGoalLike,
} from '@/api/experience'
import { conclusionDot, goalDot } from './shared'
import ConclusionModal from '@/components/goals/ConclusionModal.vue'

const route = useRoute()
const router = useRouter()
const id = Number(route.params.id)

const conclusion = ref<ExpConclusion | null>(null)
const goal = ref<ExpGoalLike | null>(null)
const error = ref('')
const conclusionModal = ref<InstanceType<typeof ConclusionModal> | null>(null)

const statusText = computed(() =>
  conclusion.value?.status === 'verified' ? '已验证' : '未验证',
)

async function load(): Promise<void> {
  try {
    const detail = await fetchConclusionDetail(id)
    conclusion.value = detail.conclusion
    goal.value = detail.goal
  } catch (e) {
    error.value = (e as Error).message
  }
}

async function toggleVerified(): Promise<void> {
  const next = conclusion.value?.status === 'verified' ? 'unverified' : 'verified'
  await setConclusionStatus(id, next)
  await load()
}

async function doDelete(): Promise<void> {
  if (!confirm('确定删除？')) return
  await deleteConclusion(id)
  router.push('/experience/conclusions')
}

onMounted(load)
</script>

<template>
  <div v-if="error" class="alert alert-error">{{ error }}</div>

  <template v-if="conclusion">
    <div class="page-header">
      <h1><i :class="conclusionDot(conclusion.status)" /> {{ conclusion.title }}</h1>
      <div class="header-actions">
        <button
          v-if="conclusion.status === 'unverified'"
          class="ds-btn ds-btn--sm ds-btn--success"
          @click="toggleVerified"
        >
          <Icon name="checkCircle" :size="13" /> 标记已验证
        </button>
        <button v-else class="ds-btn ds-btn--sm ds-btn--ghost" @click="toggleVerified">
          <i class="status-dot status-unverified" /> 标记未验证
        </button>
        <button class="ds-btn ds-btn--sm" @click="conclusionModal?.open({ id })"><Icon name="edit" :size="13" /> 编辑</button>
        <button class="ds-btn ds-btn--sm ds-btn--danger" @click="doDelete"><Icon name="delete" :size="13" /> 删除</button>
      </div>
    </div>

    <div class="detail-grid">
      <div class="detail-main">
        <div class="info-card">
          <div class="info-row">
            <span class="info-label">状态</span>
            <span><i :class="conclusionDot(conclusion.status)" /> {{ statusText }}</span>
          </div>
          <div class="info-row">
            <span class="info-label">标签</span>
            <span>{{ conclusion.tags.length ? conclusion.tags.join(', ') : '（无）' }}</span>
          </div>
          <div class="info-row">
            <span class="info-label">所属目标</span>
            <span v-if="goal"><i :class="goalDot(goal.status)" /> {{ goal.title }}</span>
            <span v-else>（未挂目标）</span>
          </div>
          <div class="info-row"><span class="info-label">创建</span><span>{{ conclusion.created_at }}</span></div>
        </div>

        <div v-if="conclusion.description" class="desc-card">
          <h3>描述</h3>
          <p>{{ conclusion.description }}</p>
        </div>
      </div>
    </div>
  </template>

  <ConclusionModal ref="conclusionModal" @saved="load" />
</template>
