<script setup lang="ts">
/**
 * 标签管理弹窗 —— 列出全部标签及使用次数，可只看未使用、删除未使用标签。
 */
import { computed, ref } from 'vue'
import { deleteTag, fetchTagStats, type TagStat } from '@/api/experience'

const emit = defineEmits<{ changed: [] }>()

const visible = ref(false)
const loading = ref(false)
const error = ref('')
const rows = ref<TagStat[]>([])
const onlyUnused = ref(false)

const shown = computed(() =>
  onlyUnused.value ? rows.value.filter((t) => t.conclusion_count === 0) : rows.value,
)
const unusedCount = computed(
  () => rows.value.filter((t) => t.conclusion_count === 0).length,
)

async function load(): Promise<void> {
  loading.value = true
  error.value = ''
  try {
    rows.value = await fetchTagStats()
  } catch (e) {
    error.value = (e as Error).message
  } finally {
    loading.value = false
  }
}

function open(): void {
  visible.value = true
  load()
}

async function remove(t: TagStat): Promise<void> {
  try {
    await deleteTag(t.id)
    rows.value = rows.value.filter((x) => x.id !== t.id)
    emit('changed')
  } catch (e) {
    error.value = (e as Error).message
  }
}

/** 一键清空所有未使用标签。 */
async function removeAllUnused(): Promise<void> {
  const targets = rows.value.filter((t) => t.conclusion_count === 0)
  for (const t of targets) {
    await deleteTag(t.id).catch(() => {})
  }
  await load()
  emit('changed')
}

defineExpose({ open })
</script>

<template>
  <div v-if="visible" class="modal-overlay" @click.self="visible = false">
    <div class="modal-card">
      <div class="modal-header">
        <h2>标签管理</h2>
        <button class="btn-close" @click="visible = false"><Icon name="close" :size="14" /></button>
      </div>

      <div class="toolbar">
        <label class="switch">
          <input v-model="onlyUnused" type="checkbox" />
          只看未使用（{{ unusedCount }}）
        </label>
        <button
          v-if="unusedCount"
          type="button"
          class="btn btn-sm btn-ghost"
          @click="removeAllUnused"
        >清空未使用</button>
      </div>

      <div class="modal-body">
        <p v-if="error" class="alert alert-error">{{ error }}</p>
        <p v-if="loading" class="empty">加载中…</p>
        <p v-else-if="!shown.length" class="empty">没有标签</p>
        <div v-for="t in shown" :key="t.id" class="tag-row">
          <span class="tag-name">{{ t.name }}</span>
          <span class="tag-count">
            结论 {{ t.conclusion_count }}
          </span>
          <button
            v-if="t.conclusion_count === 0"
            type="button"
            class="row-x"
            title="删除"
            @click="remove(t)"
          >×</button>
          <span v-else class="row-lock">使用中</span>
        </div>
      </div>

      <div class="modal-footer">
        <button type="button" class="btn btn-ghost" @click="visible = false">关闭</button>
      </div>
    </div>
  </div>
</template>

<style scoped>
.modal-overlay {
  position: fixed;
  inset: 0;
  background: var(--ds-overlay);
  backdrop-filter: blur(3px);
  display: flex;
  align-items: center;
  justify-content: center;
  z-index: 1000;
}
.modal-card {
  background: var(--ds-surface);
  border-radius: var(--ds-r-lg);
  width: 560px;
  max-width: 94vw;
  max-height: 88vh;
  display: flex;
  flex-direction: column;
  overflow: hidden;
  box-shadow: var(--ds-shadow-modal);
}
.modal-header {
  display: flex;
  align-items: center;
  justify-content: space-between;
  padding: 18px 24px 14px;
  border-bottom: 1px solid var(--ds-border);
}
.modal-header h2 {
  font-size: 1.15rem;
  margin: 0;
  color: var(--ds-text-strong);
}
.btn-close {
  background: none;
  border: none;
  font-size: 1rem;
  cursor: pointer;
  color: var(--ds-text-dim);
}
.toolbar {
  display: flex;
  align-items: center;
  justify-content: space-between;
  padding: 0.6rem 24px;
  border-bottom: 1px solid var(--ds-border);
}
.switch {
  display: flex;
  align-items: center;
  gap: 0.4rem;
  font-size: 0.85rem;
  color: var(--ds-text-soft);
  cursor: pointer;
}
.modal-body {
  padding: 0.5rem 24px 1rem;
  overflow-y: auto;
}
.tag-row {
  display: flex;
  align-items: center;
  gap: 0.75rem;
  padding: 0.45rem 0;
  border-bottom: 1px solid var(--ds-border);
}
.tag-name {
  font-weight: 600;
  flex: 1;
}
.tag-count {
  font-size: 0.78rem;
  color: var(--ds-text-dim);
}
.row-lock {
  font-size: 0.75rem;
  color: var(--ds-text-dim);
  width: 20px;
  text-align: right;
}
.row-x {
  border: none;
  background: none;
  cursor: pointer;
  color: var(--ds-text-dim);
  font-size: 1.1rem;
  line-height: 1;
  padding: 0 0.25rem;
}
.row-x:hover {
  color: #b0392e;
}
.modal-footer {
  display: flex;
  justify-content: flex-end;
  padding: 14px 24px;
  border-top: 1px solid var(--ds-border);
}
</style>
