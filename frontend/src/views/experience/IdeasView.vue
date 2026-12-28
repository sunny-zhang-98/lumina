<script setup lang="ts">
/**
 * 灵感池 —— 收件箱。零摩擦捕捉：输入框回车即存，每条只有「升级 / 丢弃」两个动作。
 * 不做排序、不打分（打分了就变成第二个方向看板，分层就废了）。
 */
import { onMounted, ref } from 'vue'
import { useRouter } from 'vue-router'
import { ElDialog } from 'element-plus'
import 'element-plus/es/components/dialog/style/css'
import { createIdea, discardIdea, listIdeas, promoteIdea, type ExpIdea } from '@/api/experience-graph'

const router = useRouter()
const ideas = ref<ExpIdea[]>([])
const loading = ref(false)
const error = ref('')

const draft = ref('')

/** 正在升级的灵感；非空时显示升级表单。 */
const promoting = ref<ExpIdea | null>(null)
const pTitle = ref('')
const pValue = ref(0)

async function load(): Promise<void> {
  loading.value = true
  error.value = ''
  try {
    ideas.value = (await listIdeas()).ideas
  } catch (e) {
    error.value = (e as Error).message
  } finally {
    loading.value = false
  }
}

async function save(): Promise<void> {
  const content = draft.value.trim()
  if (!content) return
  error.value = ''
  try {
    await createIdea(content)
    draft.value = ''
    await load()
  } catch (e) {
    error.value = (e as Error).message
  }
}

async function discard(idea: ExpIdea): Promise<void> {
  error.value = ''
  try {
    await discardIdea(idea.id)
    await load()
  } catch (e) {
    error.value = (e as Error).message
  }
}

function startPromote(idea: ExpIdea): void {
  promoting.value = idea
  pTitle.value = idea.content
  pValue.value = 0
}

async function confirmPromote(): Promise<void> {
  const idea = promoting.value
  if (!idea) return
  error.value = ''
  try {
    await promoteIdea(idea.id, {
      title: pTitle.value.trim() || undefined,
      expected_value: pValue.value,
    })
    promoting.value = null
    await load()
    router.push('/experience/goals')
  } catch (e) {
    error.value = (e as Error).message
  }
}

onMounted(load)
</script>

<template>
  <div class="page-header">
    <h1>灵感池</h1>
    <span class="empty" style="margin: 0">捕捉一切念头，先存下来，再决定要不要做</span>
  </div>

  <form class="filter-bar" @submit.prevent="save">
    <el-input
      v-model="draft"
      placeholder="记下任何念头，回车即存……"
      @keydown.enter.prevent="save"
    />
    <button type="submit" class="ds-btn ds-btn--primary" :disabled="!draft.trim()">存</button>
  </form>

  <div v-if="error" class="alert alert-error">{{ error }}</div>

  <p v-if="loading" class="empty">加载中…</p>
  <p v-else-if="!ideas.length" class="empty">灵感池是空的 —— 随手记一条</p>

  <div v-else class="card-list">
    <div v-for="idea in ideas" :key="idea.id" class="card-item">
      <div class="card-main">
        <span class="card-icon"><Icon name="idea" :size="14" /></span>
        <div>
          <div class="card-title">{{ idea.content }}</div>
          <div class="card-desc">{{ new Date(idea.created_at).toLocaleString() }}</div>
        </div>
      </div>
      <div class="idea-actions">
        <button type="button" class="ds-btn ds-btn--sm ds-btn--primary" @click="startPromote(idea)">
          <Icon name="up" :size="12" /> 升级
        </button>
        <button type="button" class="ds-btn ds-btn--sm ds-btn--ghost" @click="discard(idea)"><Icon name="delete" :size="12" /> 丢弃</button>
      </div>
    </div>
  </div>

  <!-- 升级表单：只补「预期价值」+ 可选「挂目标」，确认后灵感消失、方向进看板 -->
  <ElDialog
    :model-value="promoting !== null"
    title="升级为方向"
    width="380px"
    append-to-body
    @update:model-value="v => { if (!v) promoting = null }"
  >
    <div class="modal-box">
      <label>
        标题
        <el-input v-model="pTitle" />
      </label>
      <label>
        预期价值（越大越优先，仅用于排序）
        <el-input v-model.number="pValue" type="number" step="any" />
      </label>
    </div>

    <template #footer>
      <div class="modal-actions">
        <button type="button" class="ds-btn" @click="promoting = null">取消</button>
        <button type="button" class="ds-btn ds-btn--primary" @click="confirmPromote">确认升级</button>
      </div>
    </template>
  </ElDialog>
</template>

<style scoped>
.idea-actions {
  display: flex;
  gap: 0.5rem;
  flex-shrink: 0;
}

.modal-box {
  display: flex;
  flex-direction: column;
  gap: 0.75rem;
}

.modal-box label {
  display: flex;
  flex-direction: column;
  gap: 0.25rem;
  font-size: 0.85rem;
  color: var(--ds-text);
}

.modal-actions {
  display: flex;
  justify-content: flex-end;
  gap: 0.5rem;
}
</style>
