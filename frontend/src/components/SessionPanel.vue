<script setup lang="ts">
/**
 * 会话列表侧栏 —— 占原来角色面板的位置。
 *
 * 角色栏已经删了：角色在进会话时选定，进了就不能换。左侧剩下的常驻内容
 * 是「我在哪些会话里」，那才是这一栏真正该回答的问题。
 *
 * 会话列表原先是弹窗，挪到这里之后少一次点击：切会话是高频动作，弹窗每次
 * 都要开关一遍，成本白付。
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
  // 只显示到分钟：侧栏很窄，秒没有任何信息量
  const dt = new Date(d)
  return `${dt.getMonth() + 1}/${dt.getDate()} ${String(dt.getHours()).padStart(2, '0')}:${String(dt.getMinutes()).padStart(2, '0')}`
}

/** token 压缩显示：侧栏窄，1.2k / 3.4M 比原数字好读。 */
function formatTokens(n: number): string {
  if (n >= 1_000_000) return (n / 1_000_000).toFixed(1) + 'M'
  if (n >= 1_000) return (n / 1_000).toFixed(1) + 'k'
  return String(n)
}
</script>

<template>
  <aside class="session-panel">
    <div class="sp-head">
      <h2>会话</h2>
      <button class="btn btn-primary" @click="emit('create')">＋ 新建</button>
    </div>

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
            <span class="sp-stat" title="总 token 消耗（输入+输出+缓存）">⛁ {{ formatTokens(s.total_tokens) }}</span>
            <span class="sp-time">{{ formatDate(s.updated_at) }}</span>
          </div>
        </div>
        <button class="sp-del" title="删除会话" @click="(e: Event) => handleDelete(s.id, e)">🗑</button>
      </div>
    </div>
  </aside>
</template>

<style scoped>
.session-panel {
  width: 280px;
  min-width: 280px;
  border-right: 1px solid var(--ds-border);
  display: flex;
  flex-direction: column;
  background: var(--ds-panel-strong);
  backdrop-filter: var(--ds-glass-blur);
  color: var(--ds-text);
  overflow: hidden;
}

.sp-head {
  display: flex;
  align-items: center;
  gap: 8px;
  padding: 16px;
  border-bottom: 1px solid var(--ds-border);
  flex-shrink: 0;
}
.sp-head h2 {
  font-size: 1.1rem;
  margin: 0;
  flex: 1;
}

.sp-list {
  flex: 1;
  overflow-y: auto;
  padding: 8px;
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
  max-width: 80px;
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
  /* 默认藏起来，只在悬停该行时冒出，避免侧栏被一排垃圾桶拉低密度 */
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
