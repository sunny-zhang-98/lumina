<script setup lang="ts">
/**
 * 结论弹窗 —— 新建/编辑共用。字段：标题/描述/标签/所属方向。
 */
import { ref } from 'vue'
import { ElDialog } from 'element-plus'
import 'element-plus/es/components/dialog/style/css'
import { addConclusion, editConclusion, fetchConclusionDetail, setConclusionStatus } from '@/api/experience'
import { listGoals, type ExpGoal } from '@/api/experience-graph'

const emit = defineEmits<{ saved: [id: number] }>()

const visible = ref(false)
const saving = ref(false)
const error = ref('')
const title = ref('')
const description = ref('')
const tags = ref('')
const goalId = ref<number | null>(null)
const status = ref('unverified')
const goalOptions = ref<ExpGoal[]>([])
const editId = ref<number | null>(null)

async function open(conclusion?: { id: number }): Promise<void> {
  error.value = ''
  visible.value = true
  goalOptions.value = (await listGoals().catch(() => ({ goals: [] }))).goals
  if (conclusion) {
    editId.value = conclusion.id
    try {
      const detail = await fetchConclusionDetail(conclusion.id)
      title.value = detail.conclusion.title
      description.value = detail.conclusion.description
      tags.value = detail.conclusion.tags.join(', ')
      goalId.value = detail.conclusion.goal_id
      status.value = detail.conclusion.status
    } catch (e) {
      error.value = (e as Error).message
    }
  } else {
    editId.value = null
    title.value = ''
    description.value = ''
    tags.value = ''
    goalId.value = null
    status.value = 'unverified'
  }
}

/** 编辑态：点状态立即落库。 */
async function changeStatus(s: string): Promise<void> {
  if (editId.value === null || status.value === s) return
  error.value = ''
  try {
    await setConclusionStatus(editId.value, s)
    status.value = s
    emit('saved', editId.value)
  } catch (e) {
    error.value = (e as Error).message
  }
}

async function save(): Promise<void> {
  if (!title.value.trim()) {
    error.value = '标题不能为空'
    return
  }
  saving.value = true
  error.value = ''
  const tagList = tags.value
    .split(/[,，]/)
    .map((t) => t.trim())
    .filter(Boolean)
  try {
    if (editId.value !== null) {
      await editConclusion(editId.value, {
        title: title.value.trim(),
        description: description.value,
        tags: tagList,
        goal_id: goalId.value,
      })
      visible.value = false
      emit('saved', editId.value)
    } else {
      const { id } = await addConclusion({
        title: title.value.trim(),
        description: description.value,
        tags: tagList,
        goal_id: goalId.value,
      })
      visible.value = false
      emit('saved', id)
    }
  } catch (e) {
    error.value = (e as Error).message
  } finally {
    saving.value = false
  }
}

defineExpose({ open })
</script>

<template>
  <ElDialog
    v-model="visible"
    :title="editId !== null ? '编辑结论' : '＋ 添加结论'"
    width="560px"
    top="8vh"
    append-to-body
    destroy-on-close
    :close-on-click-modal="false"
  >
    <div class="modal-body">
      <div v-if="error" class="alert alert-error">{{ error }}</div>
      <div v-if="editId !== null">
      <label>验证状态</label>
      <div class="status-row">
        <button
          type="button"
          class="chip"
          :class="{ active: status === 'unverified' }"
          @click="changeStatus('unverified')"
        >待验证</button>
        <button
          type="button"
          class="chip"
          :class="{ active: status === 'verified' }"
          @click="changeStatus('verified')"
        ><Icon name="checkCircle" :size="12" /> 已验证</button>
      </div>
    </div>

    <label>标题 <span class="required">*</span></label>
    <input v-model="title" type="text" placeholder="例如：先备菜再开火效率更高" />

    <label>描述</label>
    <textarea v-model="description" rows="3" placeholder="详细说明这个结论"></textarea>

    <label>标签（逗号分隔）</label>
    <input v-model="tags" type="text" placeholder="烹饪, 效率" />

    <label>所属方向（可空）</label>
    <select v-model="goalId">
      <option :value="null">不挂方向</option>
      <option v-for="g in goalOptions" :key="g.id" :value="g.id">{{ g.title }}</option>
    </select>
    </div>

    <template #footer>
      <button type="button" class="btn btn-ghost" @click="visible = false">取消</button>
      <button type="button" class="btn btn-primary" :disabled="saving" @click="save">
        {{ saving ? '保存中…' : '保存' }}
      </button>
    </template>
  </ElDialog>
</template>

<style scoped>
label {
  display: block;
  margin: 0.8rem 0 0.25rem;
  font-weight: 600;
  font-size: 0.9rem;
}
label:first-child {
  margin-top: 0;
}
.status-row {
  display: flex;
  gap: 8px;
  flex-wrap: wrap;
}
.chip {
  border: 1px solid var(--ds-border-strong);
  border-radius: var(--ds-r-lg);
  padding: 4px 14px;
  background: var(--ds-surface);
  cursor: pointer;
  font-size: 13px;
}
.chip.active {
  background: var(--ds-primary);
  color: var(--ds-surface);
  border-color: var(--ds-primary);
}
input,
textarea,
select {
  width: 100%;
  padding: 0.5rem 0.7rem;
  border: 1px solid var(--ds-border-strong);
  border-radius: var(--ds-r-sm);
  font-size: 0.9rem;
  box-sizing: border-box;
}
</style>
