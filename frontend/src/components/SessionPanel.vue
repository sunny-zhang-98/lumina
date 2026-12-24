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

/**
 * 缓存命中率，口径同 `UsageMeter.vue`：cache_read / (input + cache_read + cache_creation)。
 * 分母为 0（还没发生过输入）返回 `—` —— 显示 0% 会被误读成「命中率差」。
 */
function hitRate(s: SessionInfo): string {
  const total = s.input_tokens + s.cache_read_input_tokens + s.cache_creation_input_tokens
  if (total <= 0) return '—'
  return `${((s.cache_read_input_tokens / total) * 100).toFixed(1)}%`
}

/**
 * 输入产出比：总输出 ÷ 输入侧总量（倍数）。
 * 分母含 cache_read，命中率高时比值会很小（0.00x 量级），所以小值多留几位有效数字。
 * 短会话出现几十上百倍也是正常的（一次输出比一次输入长得多），不必惊。
 * 没发生过输入返回 `—`（与命中率同一套「分母 0」处理）。
 */
function outInRatio(s: SessionInfo): string {
  const inp = s.input_tokens + s.cache_read_input_tokens + s.cache_creation_input_tokens
  if (inp <= 0) return '—'
  const r = s.output_tokens / inp
  if (r >= 100) return `${r.toFixed(0)}×`
  if (r >= 10) return `${r.toFixed(1)}×`
  if (r >= 1) return `${r.toFixed(2)}×`
  if (r >= 0.01) return `${r.toFixed(3)}×`
  if (r >= 0.0001) return `${r.toFixed(4)}×`
  if (r === 0) return '0×'
  return '<0.0001×'
}
</script>

<template>
  <div class="session-panel">
    <!-- 表头放在滚动区外：不跟随列表滚动，也就不会和内容叠在一起 -->
    <div v-if="sessions.length > 0" class="sp-head">
      <div class="sp-head-inner">
        <span />
        <span>会话</span>
        <span>SOP</span>
        <span class="sp-num">分支</span>
        <span class="sp-num">总消耗</span>
        <span class="sp-num">命中率</span>
        <span class="sp-num">总输出</span>
        <span class="sp-num">产/入</span>
        <span class="sp-num">时间</span>
      </div>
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
          <div class="sp-line">
            <span
              :class="['sp-dot', s.state ?? 'off']"
              :title="s.state === 'running' ? 'loop 运行中' : s.state === 'live' ? '内存态 live（未在跑）' : ''"
            />
            <div class="sp-title" :title="s.title">{{ s.title || '未命名会话' }}</div>
            <span class="sp-role" :title="s.sop_name ?? ''">{{ s.sop_title || s.sop_name || '' }}</span>
            <span class="sp-stat sp-branch" title="分支数（含根分支）">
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
            <span class="sp-stat" title="缓存命中率：缓存命中 ÷ 输入侧总量"><Icon name="difficulty" :size="12" /> {{ hitRate(s) }}</span>
            <span class="sp-stat sp-num" title="总输出：该会话所有调用的输出 token 之和">{{ formatTokens(s.output_tokens) }}</span>
            <span class="sp-stat sp-num" title="输入产出比：总输出 ÷ 输入侧总量（多次）">{{ outInRatio(s) }}</span>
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
  /* 数据行与表头共用同一套列宽，改一处两处都动 */
  --sp-cols: 7px minmax(0, 1fr) 100px 48px 80px 68px 68px 80px 74px;
  /* 删除按钮是绝对定位浮在行右缘的，表头右边得留出这块，否则最后两列会错位 */
  --sp-del-w: 26px;
}

/* 弹窗高度交给列表自己撑，封顶后内部滚动 —— 再长就把弹窗撑出屏幕 */
.sp-list {
  max-height: min(60vh, 520px);
  overflow-y: scroll;
  padding: 0 2px;
  display: flex;
  flex-direction: column;
  gap: 4px;
}

/* 表头在滚动区之外，不再需要 sticky —— 也就不会和滚动内容叠在一起 */
.sp-head {
  padding: 0 13px 4px;
  font-size: 0.82rem;
  color: var(--ds-text-dim);
  /* 列表右侧有滚动条时会吃掉 10px 内容宽度 —— 表头在滚动区外，
     显式把这块留出来，否则右侧几列会错位 */
  padding-right: 23px;
}
/* 与 .sp-item 的内边距已由 .sp-head 给（10px=行内 padding），
   这里只再让出删除按钮那段 */
.sp-head-inner {
  display: grid;
  grid-template-columns: var(--sp-cols);
  align-items: center;
  gap: 8px;
  margin-right: var(--sp-del-w);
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
/* 网格单行：点 · 标题 · SOP · 分支 · token · 命中率 · 时间。
   标题列 1fr 让位（省略号），其余定宽 —— 每一行同名数据都在同一列上。 */
.sp-line {
  display: grid;
  grid-template-columns: var(--sp-cols);
  align-items: center;
  gap: 8px;
  min-width: 0;
  /* 让出删除按钮的浮动位，和表头对齐 */
  margin-right: var(--sp-del-w);
}
.sp-dot {
  width: 7px;
  height: 7px;
  border-radius: 50%;
}
.sp-dot.live {
  background: var(--ds-primary);
}
.sp-dot.running {
  background: var(--ds-success);
}
/* 没有状态也占位，否则后面的列会整体左移一列 */
.sp-dot.off {
  background: transparent;
}
.sp-title {
  font-size: 0.99rem;
  font-weight: 600;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  min-width: 0;
}
.sp-role {
  font-size: 0.86rem;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  color: var(--ds-primary);
  font-weight: 600;
}
.sp-stat {
  font-size: 0.86rem;
  color: var(--ds-text-dim);
  white-space: nowrap;
  overflow: hidden;
  display: inline-flex;
  align-items: center;
  gap: 3px;
}
.sp-branch {
  justify-content: flex-start;
}
.sp-num {
  justify-content: flex-start;
  font-variant-numeric: tabular-nums;
}
.sp-icon {
  width: 12px;
  height: 12px;
  flex-shrink: 0;
}
.sp-time {
  font-size: 0.86rem;
  color: var(--ds-text-dim);
  white-space: nowrap;
  text-align: left;
}

.sp-del {
  background: none;
  border: none;
  cursor: pointer;
  color: var(--ds-text-dim);
  font-size: 0.94rem;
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
  /* ::before 的负 z-index 要有个自建层才能待在本按钮之上、
     又不盖到按钮图标 —— 否则会掉到 .sp-item 背景后面去 */
  z-index: 1;
}
/* 悬停时按钮下面垫一层渐变片：从左（被压住的文字一侧）淡出、到按钮这侧铺实，
   免得垃圾桶直接盖在时间列上、看着像文字被截断。 */
.sp-del::before {
  content: '';
  position: absolute;
  inset: 0 -6px 0 -18px;
  border-radius: var(--ds-r-sm);
  background: linear-gradient(
    to right,
    transparent 0%,
    var(--ds-surface) 60%,
    var(--ds-surface) 100%
  );
  z-index: -1;
  pointer-events: none;
  opacity: 0;
  transition: opacity 0.15s;
}
.sp-item:hover .sp-del {
  opacity: 1;
}
.sp-item:hover .sp-del::before {
  opacity: 0.92;
}
.sp-item.active .sp-del::before {
  background: linear-gradient(
    to right,
    transparent 0%,
    var(--ds-primary-bg) 60%,
    var(--ds-primary-bg) 100%
  );
}
.sp-del:hover {
  color: var(--ds-danger);
}

.sp-empty {
  color: var(--ds-text-dim);
  font-size: 0.96rem;
  text-align: center;
  padding: 24px 0;
}
</style>
