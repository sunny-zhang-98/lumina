<script setup lang="ts">
/**
 * 会话列表 —— 弹窗内容（由 ChatView 用 `el-dialog` 包起来，快捷键 `s` 打开）。
 *
 * 不再常驻一栏：小屏下那 280px 能吃掉大半个横向空间，而切会话不是每分钟
 * 都在做的事。这里只管「列表长什么样」，外壳（宽度、关闭）交给外面。
 */
import { ref, watch } from 'vue'
import { deleteSession, fetchSessions, type SessionInfo } from '@/api/chat'

const props = defineProps<{
  currentSessionId: string | null
}>()

const emit = defineEmits<{
  select: [sessionId: string]
  create: []
  /** 删掉的是当前会话时，父组件要把界面清空 */
  deleted: [sessionId: string]
}>()

const sessions = ref<SessionInfo[]>([])
const loading = ref(false)

async function reload(): Promise<void> {
  loading.value = true
  try {
    sessions.value = await fetchSessions()
  } catch (e) {
    console.error('Failed to load sessions:', e)
  } finally {
    loading.value = false
  }
}

// 切会话后列表要刷新（标题可能是刚由第一条消息补上的）
watch(() => props.currentSessionId, () => void reload(), { immediate: true })

// 弹窗每次打开都要重拉：关着的那段时间可能新建 / 删除了会话，
// 只靠上面那个 watch 会看到一份过期列表。
defineExpose({ reload })

function handleDelete(sid: string, e: Event): void {
  e.stopPropagation()
  if (!confirm('确定删除这个会话？')) return
  deleteSession(sid)
    .then(() => {
      sessions.value = sessions.value.filter(s => s.id !== sid)
      emit('deleted', sid)
    })
    .catch(err => console.error('Failed to delete session:', err))
}

function formatDate(d: string): string {
  const dt = new Date(d)
  return `${dt.getMonth() + 1}/${dt.getDate()} ${String(dt.getHours()).padStart(2, '0')}:${String(dt.getMinutes()).padStart(2, '0')}`
}

/** token 压缩显示：1.2k / 3.4M 比原数字好读。 */
function formatTokens(n: number): string {
  if (n >= 1_000_000) return (n / 1_000_000).toFixed(1) + 'M'
  if (n >= 1_000) return (n / 1_000).toFixed(1) + 'k'
  return String(n)
}
</script>

<template>
  <div class="session-panel">
    <div class="sp-list">
      <div v-if="loading && sessions.length === 0" class="sp-empty">加载中…</div>
      <div v-else-if="sessions.length === 0" class="sp-empty">还没有会话</div>

      <div
        v-for="s in sessions"
        :key="s.id"
        :class="['sp-item', { active: s.id === currentSessionId }]"
        @click="emit('select', s.id)"
      >
        <div class="sp-item-main">
          <div class="sp-title">{{ s.title || '未命名会话' }}</div>
          <div class="sp-meta">
            <span v-if="s.sop_name" class="sp-role" :title="s.sop_name">{{ s.sop_title || s.sop_name }}</span>
            <span class="sp-stat" title="分支数（含根分支）">
              <svg class="sp-icon" viewBox="0 0 16 16" fill="none" stroke="currentColor"
                   stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round">
                <path d="M4 14V4" />
                <path d="M4 10.7Q4 6 8 6.85Q12 7 12 3" />
                <circle cx="4" cy="3" r="1.4" fill="currentColor" stroke="none" />
                <circle cx="12" cy="3" r="1.4" fill="currentColor" stroke="none" />
              </svg>
              {{ s.branch_count }}
            </span>
            <span class="sp-stat" title="总 token 消耗（输入+输出+缓存）"><Icon name="coin" :size="12" /> {{ formatTokens(s.total_tokens) }}</span>
            <span class="sp-time">{{ formatDate(s.updated_at) }}</span>
          </div>
        </div>
        <button class="sp-del" title="删除会话" @click="(e: Event) => handleDelete(s.id, e)"><Icon name="delete" :size="13" /></button>
      </div>
    </div>
  </div>
</template>

<style scoped>
.session-panel {
  display: flex;
  flex-direction: column;
  color: var(--ds-text);
}

/* 弹窗高度交给列表自己撑，封顶后内部滚动 —— 再长就把弹窗撑出屏幕 */
.sp-list {
  max-height: min(60vh, 520px);
  overflow-y: auto;
  padding: 0 2px;
  display: flex;
  flex-direction: column;
  gap: 4px;
}

.sp-item {
  display: flex;
  align-items: center;
  gap: 6px;
  padding: 8px 10px;
  border: 1px solid var(--ds-border);
  border-radius: var(--ds-r-sm);
  background: var(--ds-surface);
  cursor: pointer;
  transition: border-color 0.15s, background 0.15s;
  position: relative;
}
.sp-item:hover {
  border-color: var(--ds-primary-border-soft);
}
.sp-item.active {
  border-color: var(--ds-primary);
  background: var(--ds-primary-bg);
}

.sp-item-main {
  flex: 1;
  min-width: 0;
}
.sp-title {
  font-size: 0.85rem;
  font-weight: 600;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.sp-meta {
  font-size: 0.72rem;
  color: var(--ds-text-dim);
  margin-top: 3px;
  display: flex;
  align-items: center;
  gap: 8px;
  flex-wrap: wrap;
}
.sp-role {
  max-width: 120px;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  color: var(--ds-primary);
  font-weight: 600;
}
.sp-stat {
  white-space: nowrap;
  display: inline-flex;
  align-items: center;
  gap: 3px;
}
.sp-icon {
  width: 12px;
  height: 12px;
  flex-shrink: 0;
}
.sp-time {
  margin-left: auto;
  white-space: nowrap;
}

.sp-del {
  background: none;
  border: none;
  cursor: pointer;
  color: var(--ds-text-dim);
  font-size: 0.8rem;
  padding: 2px 4px;
  border-radius: var(--ds-r-sm);
  /* 绝对定位到行右缘，完全脱离横向布局，不再挤占标题宽度 */
  position: absolute;
  top: 50%;
  right: 6px;
  transform: translateY(-50%);
  /* 默认藏起来，只在悬停该行时冒出，避免列表被一排垃圾桶拉低密度 */
  opacity: 0;
  transition: opacity 0.15s, color 0.15s;
}
.sp-item:hover .sp-del {
  opacity: 1;
}
.sp-del:hover {
  color: var(--ds-danger);
}

.sp-empty {
  color: var(--ds-text-dim);
  font-size: 0.82rem;
  text-align: center;
  padding: 24px 0;
}
</style>
