<script setup lang="ts">
/**
 * 资本 —— 独立条目清单：我手里有什么。
 * 每条可标记「已获得 / 未获得」，只有「记录 / 编辑 / 删除」。
 */
import { onMounted, ref } from 'vue'
import {
  createCapital,
  deleteCapital,
  listCapitals,
  setCapitalStatus,
  updateCapital,
  type ExpCapital,
} from '@/api/experience-graph'

const capitals = ref<ExpCapital[]>([])
const loading = ref(false)
const error = ref('')

const draftTitle = ref('')
const draftDesc = ref('')

/** 正在编辑的条目；非空时显示编辑表单。 */
const editing = ref<ExpCapital | null>(null)
const eTitle = ref('')
const eDesc = ref('')

async function load(): Promise<void> {
  loading.value = true
  error.value = ''
  try {
    capitals.value = (await listCapitals()).capitals
  } catch (e) {
    error.value = (e as Error).message
  } finally {
    loading.value = false
  }
}

async function save(): Promise<void> {
  const title = draftTitle.value.trim()
  if (!title) return
  error.value = ''
  try {
    await createCapital({ title, description: draftDesc.value.trim() })
    draftTitle.value = ''
    draftDesc.value = ''
    await load()
  } catch (e) {
    error.value = (e as Error).message
  }
}

/** 切换是否已获得。 */
async function toggleStatus(c: ExpCapital): Promise<void> {
  error.value = ''
  try {
    await setCapitalStatus(c.id, c.status === 'acquired' ? 'pending' : 'acquired')
    await load()
  } catch (e) {
    error.value = (e as Error).message
  }
}

function startEdit(c: ExpCapital): void {
  editing.value = c
  eTitle.value = c.title
  eDesc.value = c.description
}

async function confirmEdit(): Promise<void> {
  const c = editing.value
  if (!c) return
  error.value = ''
  try {
    await updateCapital(c.id, { title: eTitle.value.trim(), description: eDesc.value.trim() })
    editing.value = null
    await load()
  } catch (e) {
    error.value = (e as Error).message
  }
}

async function remove(c: ExpCapital): Promise<void> {
  error.value = ''
  try {
    await deleteCapital(c.id)
    await load()
  } catch (e) {
    error.value = (e as Error).message
  }
}

onMounted(load)
</script>

<template>
  <div class="page-header">
    <h1>资本</h1>
    <span class="empty" style="margin: 0">我手里有什么，能不能用得上</span>
  </div>

  <form class="filter-bar" @submit.prevent="save">
    <input v-model="draftTitle" type="text" placeholder="一份资本，例如「能独立落地系统」" style="flex: 1" />
    <input v-model="draftDesc" type="text" placeholder="说明（可选）" style="flex: 1" />
    <button type="submit" class="btn btn-primary" :disabled="!draftTitle.trim()">存</button>
  </form>

  <div v-if="error" class="alert alert-error">{{ error }}</div>

  <p v-if="loading" class="empty">加载中…</p>
  <p v-else-if="!capitals.length" class="empty">还没有资本条目 —— 写一条</p>

  <div v-else class="card-list">
    <div v-for="c in capitals" :key="c.id" class="card-item">
      <div class="card-main">
        <span class="card-icon">
          <i :class="c.status === 'acquired' ? 'status-dot status-verified' : 'status-dot status-unverified'" />
        </span>
        <div>
          <div class="card-title">{{ c.title }}</div>
          <div v-if="c.description" class="card-desc">{{ c.description }}</div>
        </div>
      </div>
      <div class="value-actions">
        <button type="button" class="btn btn-sm" @click="toggleStatus(c)">
          {{ c.status === 'acquired' ? '已获得' : '未获得' }}
        </button>
        <button type="button" class="btn btn-sm btn-ghost" @click="startEdit(c)">编辑</button>
        <button type="button" class="btn btn-sm btn-ghost" @click="remove(c)">删除</button>
      </div>
    </div>
  </div>

  <div v-if="editing" class="modal-mask" @click.self="editing = null">
    <div class="modal-box">
      <h3>编辑资本</h3>
      <label>
        标题
        <input v-model="eTitle" type="text" />
      </label>
      <label>
        说明
        <input v-model="eDesc" type="text" />
      </label>
      <div class="modal-actions">
        <button type="button" class="btn" @click="editing = null">取消</button>
        <button type="button" class="btn btn-primary" @click="confirmEdit">保存</button>
      </div>
    </div>
  </div>
</template>

<style scoped>
.value-actions {
  display: flex;
  gap: 0.5rem;
  flex-shrink: 0;
}

.modal-mask {
  position: fixed;
  inset: 0;
  background: var(--ds-overlay);
  display: flex;
  align-items: center;
  justify-content: center;
  z-index: 50;
}

.modal-box {
  background: var(--ds-surface);
  border-radius: var(--ds-r-md);
  padding: 1.25rem 1.5rem;
  width: 380px;
  max-width: 90vw;
  display: flex;
  flex-direction: column;
  gap: 0.75rem;
}

.modal-box h3 {
  margin: 0;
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
  margin-top: 0.25rem;
}
</style>
