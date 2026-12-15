<script setup lang="ts">
/**
 * 指令库管理页：查看 / 排序 / 编辑 / 删除 / 新建全部指令。
 *
 * 排序与搜索走后端（`listInstructions`），因为排序可能基于全量。
 */
import { computed, onMounted, ref } from 'vue'
import { ElMessage } from 'element-plus'
import {
  createInstruction,
  deleteInstruction,
  listInstructions,
  updateInstruction,
  type Instruction,
  type SortKey,
  type SortOrder,
} from '@/api/instructions'

const rows = ref<Instruction[]>([])
const keyword = ref('')
const sort = ref<SortKey>('count')
const order = ref<SortOrder>('desc')
const loading = ref(false)
const editingId = ref<number | null>(null)
const editContent = ref('')
const editNote = ref('')
const newContent = ref('')

/** 当前选中（正在编辑）的行 */
const selectedRow = computed(() => rows.value.find(r => r.id === editingId.value) ?? null)

async function load(): Promise<void> {
  loading.value = true
  try {
    rows.value = await listInstructions(keyword.value, sort.value, order.value, 200)
  } catch (e) {
    console.error('load instructions failed:', e)
  } finally {
    loading.value = false
  }
}

function toggleOrder(): void {
  order.value = order.value === 'desc' ? 'asc' : 'desc'
  void load()
}

async function add(): Promise<void> {
  const text = newContent.value.trim()
  if (!text) return
  try {
    await createInstruction(text)
    newContent.value = ''
    await load()
  } catch (e) {
    ElMessage.error('保存失败')
    console.error(e)
  }
}

function startEdit(row: Instruction): void {
  editingId.value = row.id
  editContent.value = row.content
  editNote.value = row.note
}

function cancelEdit(): void {
  editingId.value = null
  editContent.value = ''
  editNote.value = ''
}

async function commitEdit(): Promise<void> {
  const id = editingId.value
  const text = editContent.value.trim()
  if (id === null || !text) return
  try {
    await updateInstruction(id, { content: text, note: editNote.value })
    cancelEdit()
    await load()
  } catch (e) {
    ElMessage.error('保存失败')
    console.error(e)
  }
}

async function remove(row: Instruction): Promise<void> {
  if (row.id === null) return
  if (!confirm(`删除指令「${row.content.slice(0, 20)}」？`)) return
  await deleteInstruction(row.id)
  await load()
}

onMounted(load)
</script>

<template>
  <div class="instructions-page">
    <h2>指令库</h2>

    <div class="toolbar">
      <input
        v-model="keyword"
        class="ds-input search"
        placeholder="搜索指令正文…"
        @input="load"
      />
      <el-select v-model="sort" class="sort" @change="load">
        <el-option value="count" label="按使用次数" />
        <el-option value="last_used" label="按上次使用" />
        <el-option value="created" label="按创建时间" />
      </el-select>
      <button class="ds-btn" @click="toggleOrder">{{ order === 'desc' ? '↓ 降序' : '↑ 升序' }}</button>
    </div>

    <div class="add-row">
      <input
        v-model="newContent"
        class="ds-input"
        placeholder="新增指令正文，回车保存"
        @keydown.enter="add"
      />
      <button class="ds-btn ds-btn--primary" @click="add">新增</button>
    </div>

    <div v-if="loading" class="hint">加载中…</div>
    <div v-else class="split">
      <!-- 左：列表 -->
      <div class="pane list-pane">
        <div
          v-for="row in rows"
          :key="row.id ?? row.content"
          class="row"
          :class="{ selected: editingId === row.id }"
          @click="startEdit(row)"
        >
          <div class="row-content">{{ row.content }}</div>
          <div class="row-meta">
            <span v-if="row.note" class="note">{{ row.note }}</span>
            <span class="dim">×{{ row.use_count }}</span>
          </div>
        </div>
        <div v-if="!rows.length" class="hint">暂无指令</div>
      </div>

      <!-- 右：编辑 -->
      <div class="pane edit-pane">
        <template v-if="editingId !== null">
          <div class="field">
            <label>正文</label>
            <textarea v-model="editContent" rows="6" class="ds-input grow" />
          </div>
          <div class="field">
            <label>备注</label>
            <input v-model="editNote" class="ds-input" placeholder="选填" />
          </div>
          <div class="field dim">
            <span>使用 {{ selectedRow?.use_count ?? 0 }} 次</span>
            <span>创建于 {{ selectedRow?.created_at ? new Date(selectedRow.created_at).toLocaleString() : '—' }}</span>
          </div>
          <div class="actions">
            <button class="ds-btn ds-btn--danger" @click="remove(selectedRow!)">删除</button>
            <button class="ds-btn" @click="cancelEdit">取消</button>
            <button class="ds-btn ds-btn--primary" @click="commitEdit">保存</button>
          </div>
        </template>
        <div v-else class="hint">从左侧选择一条指令编辑</div>
      </div>
    </div>
  </div>
</template>

<style scoped>
.instructions-page {
  max-width: 1100px;
  margin: 0 auto;
  padding: 24px 16px;
}
.toolbar,
.add-row {
  display: flex;
  gap: 8px;
  align-items: center;
  margin-bottom: 12px;
}
.search,
.add-row input {
  flex: 1;
  min-width: 0;
}
/* 下拉框宽度按内容，别被撑开 */
.sort {
  width: 150px;
  flex: none;
}
.split {
  display: flex;
  gap: 16px;
  align-items: flex-start;
}
.pane {
  border: 1px solid var(--ds-border);
  border-radius: 10px;
  padding: 12px;
}
.list-pane {
  width: 320px;
  flex-shrink: 0;
  max-height: 70vh;
  overflow-y: auto;
}
.edit-pane {
  flex: 1;
  min-height: 240px;
}
.row {
  padding: 8px 10px;
  border-radius: 8px;
  cursor: pointer;
}
.row:hover {
  background: var(--ds-surface-2);
}
.row.selected {
  background: var(--ds-accent-bg);
}
.row-content {
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  font-size: 13px;
}
.row-meta {
  display: flex;
  gap: 8px;
  margin-top: 2px;
  font-size: 12px;
  color: var(--ds-text-dim);
}
.row-meta .note {
  flex: 1;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.field {
  display: flex;
  flex-direction: column;
  gap: 6px;
  margin-bottom: 12px;
}
.field label {
  font-size: 12px;
  color: var(--ds-text-dim);
}
.field textarea,
.field input {
  resize: vertical;
}
.field.dim {
  flex-direction: row;
  gap: 16px;
}
.actions {
  display: flex;
  justify-content: flex-end;
  gap: 8px;
}
.dim {
  color: var(--ds-text-dim);
  font-size: 12px;
}
.hint {
  color: var(--ds-text-dim);
}
</style>
