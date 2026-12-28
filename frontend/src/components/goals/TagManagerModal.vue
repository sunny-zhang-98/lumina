<script setup lang="ts">
/**
 * 标签管理弹窗 —— 列出全部标签及使用次数，可只看未使用、删除未使用标签。
 *
 * 外壳用 `ElDialog`：遮罩、动画、Esc、焦点约束、a11y 属性都由它托管。
 */
import { computed, ref } from 'vue'
import { ElDialog } from 'element-plus'
import 'element-plus/es/components/dialog/style/css'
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
  <ElDialog
    v-model="visible"
    title="标签管理"
    width="560px"
    top="12vh"
    append-to-body
    destroy-on-close
    class="tag-manager-dialog"
  >
    <div class="modal-card">
      <div class="toolbar">
        <label class="switch">
          <el-checkbox v-model="onlyUnused" />
          只看未使用（{{ unusedCount }}）
        </label>
        <button
          v-if="unusedCount"
          type="button"
          class="ds-btn ds-btn--sm ds-btn--ghost"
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
    </div>

    <template #footer>
      <div class="modal-footer">
        <button type="button" class="ds-btn ds-btn--ghost" @click="visible = false">关闭</button>
      </div>
    </template>
  </ElDialog>
</template>

<style scoped>
.modal-card {
  display: flex;
  flex-direction: column;
  overflow: hidden;
  max-height: 70vh;
}
.toolbar {
  display: flex;
  align-items: center;
  justify-content: space-between;
  padding: 0.6rem 0;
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
  padding: 0;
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
}
</style>
