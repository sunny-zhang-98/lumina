<script setup lang="ts">
import { ref, computed, watch, nextTick } from 'vue'
import type { Message, MessageAction } from '@/api/chat'

const props = defineProps<{
  messages: Message[]
  /** 窗口起点：轮次 ≤ 它的整轮排除（0 = 不排除）。 */
  winFrom: number
  /** 简写终点：起点之后到这一轮（含）简写；再往后保留原文。 */
  winSummarize: number
  /** 当前分支一共几轮。 */
  totalTurns: number
  /** 每轮 token：轮锚点 id → 估算值。 */
  turnTokens: Record<string, number>
  /** 只显示会进上下文的消息。 */
  onlyInContext: boolean
  /** 每条消息的当前状态：`original` / `summarize` / `compress` / `exclude`。 */
  statuses: Record<string, string>
}>()

const emit = defineEmits<{
  scrollTo: [messageId: string]
  /** 设窗口两个轮次边界。 */
  setWindows: [winFrom: number, winSummarize: number]
  /** 切换「只看未排除」。 */
  toggleOnlyInContext: []
  /** 批量改标记（拖选出来的若干轮锚点）。 */
  bulkAction: [ids: string[], action: MessageAction | null]
}>()

/** 面板里拖选中的消息 id（= 轮锚点）。 */
const selectedIds = ref<Set<string>>(new Set())

/** 目录列表的滚动容器：轮次一多就撑出滚动条，要贴到最新那一轮。 */
const listEl = ref<HTMLElement | null>(null)

// ── 拖动调宽 ────────────────────────────────────────────────────────────────
// 从右往左拖 = 变宽，所以偏移量取负。
const MIN_W = 320
const MAX_W = 640
const panelWidth = ref(360)
const dragging = ref(false)

function startResize(e: MouseEvent): void {
  const startX = e.clientX
  const startW = panelWidth.value
  dragging.value = true

  const onMove = (ev: MouseEvent) => {
    const next = startW - (ev.clientX - startX)
    panelWidth.value = Math.min(MAX_W, Math.max(MIN_W, next))
  }
  const onUp = () => {
    dragging.value = false
    window.removeEventListener('mousemove', onMove)
    window.removeEventListener('mouseup', onUp)
  }
  window.addEventListener('mousemove', onMove)
  window.addEventListener('mouseup', onUp)
}

const userMessages = computed(() =>
  // 不用再操心「后端把工具返回存成了 role='user'」—— 那是数据库的行布局，
  // 加载时已经由 `toUiMessages` 并回它所属的 assistant 气泡了。
  props.messages.filter(m => m.role === 'user'),
)

// 轮数一变就把目录贴到底：从上往下是旧→新，最新那一轮在最下面，
// 停在顶部看到的是最早的话。刷新灌入历史、发新消息、切「只看未排除」都走这里。
watch(
  () => userMessages.value.length,
  async () => {
    await nextTick()
    if (listEl.value) listEl.value.scrollTop = listEl.value.scrollHeight
  },
)

/** 状态标签文字。 */
function statusLabel(status: string): string {
  switch (status) {
    case 'original': return '原文'
    case 'keep': return '保留'
    case 'summarize': return '简写'
    case 'compress': return '压缩'
    case 'exclude': return '排除'
    default: return ''
  }
}

/** 10480 → "10.5k"；小于 1000 原样显示。与 header 那颗 chip 同一口径。 */
function formatTokens(n: number): string {
  if (n < 1000) return String(n)
  if (n < 1_000_000) return `${(n / 1000).toFixed(1)}k`
  return `${(n / 1_000_000).toFixed(1)}M`
}

function getPreview(msg: Message): string {  const textBlock = msg.content.find(b => b.type === 'text')
  if (!textBlock || textBlock.type !== 'text') return '(非文本消息)'
  return textBlock.text.slice(0, 50) + (textBlock.text.length > 50 ? '...' : '')
}

// ── 拖选（按住一行拖到另一行 = 区间多选）───────────────────────────────────
// 用自绘的选择条而不是 CSS `user-select`：这些行本来就是可点的目录项，
// 真去选文本会和点击打架。
const anchorIdx = ref<number | null>(null)

function idxOf(msg: Message): number {
  return userMessages.value.indexOf(msg)
}

function applyDrag(from: number, to: number): void {
  const a = Math.min(from, to)
  const b = Math.max(from, to)
  selectedIds.value = new Set(userMessages.value.slice(a, b + 1).map(m => m.id))
}

function onItemDown(e: MouseEvent, msg: Message): void {
  if (e.button !== 0 || e.shiftKey) return
  e.preventDefault()
  const startX = e.clientX
  const startY = e.clientY
  const startIdx = idxOf(msg)
  // 按下即选中这一行；已经只有它被选中 = 取消。preventDefault 会吃掉后面的
  // click 事件，所以选中必须在这里做，不能靠 @click。
  const already = selectedIds.value.size === 1 && selectedIds.value.has(msg.id)
  selectedIds.value = already ? new Set() : new Set([msg.id])
  anchorIdx.value = startIdx
  let moved = false
  const onMove = (ev: MouseEvent) => {
    if (!moved && Math.abs(ev.clientX - startX) + Math.abs(ev.clientY - startY) < 4) return
    moved = true
    const el = document.elementFromPoint(ev.clientX, ev.clientY) as HTMLElement | null
    const id = el?.closest('[data-msg-id]')?.getAttribute('data-msg-id')
    const idx = id ? userMessages.value.findIndex(m => m.id === id) : -1
    if (idx >= 0) applyDrag(startIdx, idx)
  }
  const onUp = () => {
    window.removeEventListener('mousemove', onMove)
    window.removeEventListener('mouseup', onUp)
    anchorIdx.value = null
    if (!moved && !already) emit('scrollTo', msg.id)
  }
  window.addEventListener('mousemove', onMove)
  window.addEventListener('mouseup', onUp)
}

/** 批量改标记。整轮锚点在这里 = 用户消息本身，后端按轮渲染。 */
function applyBulk(action: MessageAction | null): void {
  if (!selectedIds.value.size) return
  emit('bulkAction', [...selectedIds.value], action)
}

const bulkLabel: Record<MessageAction, string> = {
  keep: '保留',
  compress: '压缩',
  summarize: '简写',
  exclude: '排除',
}

/** 选中区间开头的轮号（1-based）。 */
function selectedFirstTurn(): number {
  const nums = [...selectedIds.value]
    .map(id => userMessages.value.findIndex(m => m.id === id) + 1)
    .filter(n => n > 0)
  return Math.min(...nums)
}

/**
 * 把「排除边界」设在选中范围的开头：这一轮以及更早的整轮排除。
 * 简写终点保持在原处（不小于新起点）。
 */
function excludeFromHere(): void {
  const from = selectedFirstTurn()
  emit('setWindows', from, Math.max(from, props.winSummarize))
}

/** 把「简写终点」设在选中范围的开头：这一轮及更早的简写，再往后保留原文。 */
function summarizeToHere(): void {
  const to = selectedFirstTurn()
  // 简写终点必须 > 排除边界，否则窗口里没有可简写的区间。选中范围比边界靠前时
  // 把排除边界一起收窄到 to-1。
  emit('setWindows', Math.min(props.winFrom, to - 1), to)
}
</script>

<template>
  <aside class="nav-panel" :style="{ width: panelWidth + 'px' }">
    <div
      class="nav-resize"
      :class="{ dragging }"
      title="拖动调宽"
      @mousedown="startResize"
    ></div>
    <div class="nav-body">
    <div class="nav-header">📑 消息目录</div>
    <div class="nav-list" v-if="userMessages.length" ref="listEl">
      <div
        v-for="(msg, i) in userMessages"
        :key="msg.id"
        class="nav-item"
        :class="{ selected: selectedIds.has(msg.id) }"
        :data-msg-id="msg.id"
        title="单击选中这一轮（再点取消）；按住拖到另一行 = 区间多选"
        @mousedown="onItemDown($event, msg)"
      >
        <span
          class="nav-index"
          :class="{ 'idx-exclude': i + 1 <= winFrom, 'idx-summary': i + 1 > winFrom && i + 1 <= winSummarize }"
        >{{ i + 1 }}</span>
        <span class="nav-preview">{{ getPreview(msg) }}</span>
        <span v-if="turnTokens[msg.id] !== undefined" class="nav-tokens" title="这一轮自身内容的 token 估算">{{ formatTokens(turnTokens[msg.id] ?? 0) }}</span>
        <span
          v-if="statuses[msg.id]"
          class="nav-status"
          :class="statuses[msg.id]"
        >{{ statusLabel(statuses[msg.id] ?? '') }}</span>
      </div>
    </div>
    <div v-else class="nav-empty">暂无用户消息</div>

    <!-- 拖选出来的区间：批量改标记 -->
    <div v-if="selectedIds.size" class="nav-bulk">
      <span class="bulk-count">已选 {{ selectedIds.size }} 轮（{{ selectedIds.size === 1 ? '' : '第 ' }}{{
        [...selectedIds].map(id => userMessages.findIndex(m => m.id === id) + 1).filter(n => n > 0).sort((a, b) => a - b).join('、')
      }} 轮）</span>
      <div class="bulk-btns">
        <button
          v-for="(label, key) in bulkLabel"
          :key="key"
          class="action-chip"
          :class="{ 'chip-warn': key === 'summarize', 'chip-danger': key === 'exclude', 'chip-accent': key === 'compress' }"
          @click="applyBulk(key)"
        >{{ label }}</button>
        <button class="action-chip" title="清除标记" @click="applyBulk(null)">清除</button>
        <button class="action-chip" @click="selectedIds = new Set()">取消选择</button>
      </div>
    </div>

    <!-- 上下文窗口控制器：排除边界（简写终点保持原值）+ 只看未排除 -->
    <div class="nav-controls">
      <div class="ctrl-total">
        <b>{{ winFrom }}</b> 前排除 ／ 简写止 <b>{{ winSummarize }}</b> ／ 共 <b>{{ totalTurns }}</b> 轮
      </div>
      <div class="bulk-btns">
        <button
          class="action-chip chip-danger"
          :disabled="!selectedIds.size"
          title="选中范围的第一轮及更早的整轮排除"
          @click="excludeFromHere"
        >排除至此</button>
        <button
          class="action-chip chip-warn"
          :disabled="!selectedIds.size"
          title="选中范围的第一轮及更早的简写，再往后保留原文"
          @click="summarizeToHere"
        >简写至此</button>
      </div>
      <button
        class="only-toggle"
        :class="{ active: onlyInContext }"
        title="只显示这次会进上下文的消息（超出窗口和排除的都隐藏）"
        @click="emit('toggleOnlyInContext')"
      >👁 {{ onlyInContext ? '只看未排除' : '显示全部' }}</button>
    </div>
    </div>
  </aside>
</template>

<style scoped>
.nav-panel {
  flex-shrink: 0;
  display: flex;
  flex-direction: row;
  background: var(--ds-surface);
  overflow: hidden;
}

/* 拖动手柄：贴在面板左沿，抓它调宽度。默认几乎看不见，悬停 / 拖动时点亮。 */
.nav-resize {
  width: 5px;
  flex-shrink: 0;
  cursor: col-resize;
  background: transparent;
  transition: background 0.15s;
}
.nav-resize:hover,
.nav-resize.dragging {
  background: var(--ds-primary);
}

.nav-body {
  flex: 1;
  min-width: 0;
  display: flex;
  flex-direction: column;
}

.nav-header {
  padding: 16px;
  font-size: 0.9rem;
  font-weight: 600;
  color: var(--ds-text-strong);
  border-bottom: 1px solid var(--ds-border);
  flex-shrink: 0;
}

.nav-list {
  flex: 1;
  overflow-y: auto;
  padding: 8px;
  display: flex;
  flex-direction: column;
  gap: 4px;
}

.nav-item {
  display: flex;
  align-items: center;
  gap: 8px;
  padding: 8px 10px;
  border-radius: var(--ds-r-sm);
  cursor: pointer;
  font-size: 0.82rem;
  color: var(--ds-text);
  transition: background 0.15s;
  border: 1px solid transparent;
}

.nav-item.selected {
  background: var(--ds-primary-bg);
  border-color: var(--ds-primary);
}

/* 拖选区间的批量操作条（贴着消息列表底部） */
.nav-bulk {
  flex-shrink: 0;
  border-top: 1px solid var(--ds-border);
  padding: 8px 10px;
  display: flex;
  flex-direction: column;
  gap: 6px;
  background: var(--ds-surface-2);
}
.bulk-count { font-size: 0.72rem; color: var(--ds-text-soft); }
.bulk-btns { display: flex; flex-wrap: wrap; gap: 4px; }

/* 批量条里的 chip 复用消息气泡那套样式（这里没有气泡，给个本地版本） */
.action-chip {
  background: var(--ds-surface-2);
  border: 1px solid var(--ds-border);
  color: var(--ds-text-soft);
  border-radius: var(--ds-r-sm);
  padding: 3px 8px;
  font-size: 0.72rem;
  cursor: pointer;
}
.action-chip:hover {
  background: var(--ds-surface-3);
  border-color: var(--ds-border-strong);
  color: var(--ds-text);
}
.action-chip:disabled { opacity: 0.45; cursor: default; }

/* 边界按钮各有专属颜色：简写黄、排除红，和序号上的窗口标记同色系 */
.action-chip.chip-warn {
  border-color: var(--ds-warning);
  color: var(--ds-warning);
}
.action-chip.chip-warn:hover:not(:disabled) {
  background: var(--ds-warning-bg);
}
.action-chip.chip-danger {
  border-color: var(--ds-danger);
  color: var(--ds-danger);
}
.action-chip.chip-danger:hover:not(:disabled) {
  background: var(--ds-danger-bg);
}
.action-chip.chip-accent {
  border-color: var(--ds-primary);
  color: var(--ds-primary);
}
.action-chip.chip-accent:hover:not(:disabled) {
  background: var(--ds-primary-bg);
}

.nav-item:hover {
  background: var(--ds-primary-bg);
  border-color: var(--ds-primary);
}

.nav-index {
  flex-shrink: 0;
  width: 20px;
  height: 20px;
  display: flex;
  align-items: center;
  justify-content: center;
  background: var(--ds-border);
  border-radius: 50%;
  font-size: 0.7rem;
  color: var(--ds-text-dim);
  font-weight: 600;
}

.nav-preview {
  flex: 1;
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

/* 状态标签：常显，不能藏在 hover 里 —— 「这轮进不进上下文」是列表的主要信息 */
/* 每轮的 token 估算：弱化显示，别和状态标签抢眼球 */
.nav-tokens {
  flex-shrink: 0;
  font-size: 0.66rem;
  color: var(--ds-text-dim);
  font-family: var(--ds-font-mono);
  white-space: nowrap;
}

/* 窗口内序号配色：≤排除边界 = 红，排除边界..简写终点 = 黄，再往后 = 默认灰 */
.nav-index.idx-exclude {
  background: var(--ds-danger-bg);
  color: var(--ds-danger);
}
.nav-index.idx-summary {
  background: var(--ds-warning-bg);
  color: var(--ds-warning);
}

.nav-status {
  flex-shrink: 0;
  font-size: 0.66rem;
  padding: 1px 6px;
  border-radius: var(--ds-r-sm);
  background: var(--ds-surface-3);
  color: var(--ds-text-soft);
  white-space: nowrap;
}

.nav-status.exclude {
  background: var(--ds-danger-bg);
  border: 1px solid var(--ds-danger-border-soft);
  color: var(--ds-danger);
  text-decoration: line-through;
}

.nav-status.summarize {
  background: var(--ds-warning-bg);
  border: 1px solid var(--ds-warning-border);
  color: var(--ds-warning);
}

.nav-status.compress {
  background: var(--ds-primary-bg);
  border: 1px solid var(--ds-primary-border);
  color: var(--ds-primary);
}

.nav-status.keep {
  background: var(--ds-success-bg);
  border: 1px solid var(--ds-success-border);
  color: var(--ds-success);
}

.nav-empty {
  flex: 1;
  padding: 16px;
  font-size: 0.8rem;
  color: var(--ds-text-dim);
  text-align: center;
}

/* ── 窗口控制器（面板底部固定）───────────────────────────────────────────── */

.nav-controls {
  flex-shrink: 0;
  border-top: 1px solid var(--ds-border);
  padding: 10px;
  display: flex;
  flex-direction: column;
  gap: 8px;
}


.ctrl-total {
  font-size: 0.72rem;
  color: var(--ds-text-dim);
}
.ctrl-total b { color: var(--ds-text-strong); }

.only-toggle {
  background: var(--ds-surface-2);
  border: 1px solid var(--ds-border);
  color: var(--ds-text-soft);
  border-radius: var(--ds-r-sm);
  padding: 5px 10px;
  font-size: 0.76rem;
  cursor: pointer;
  transition: background 0.15s, border-color 0.15s;
}
.only-toggle:hover {
  background: var(--ds-surface-3);
  border-color: var(--ds-border-strong);
  color: var(--ds-text);
}
.only-toggle.active {
  background: var(--ds-primary);
  border-color: var(--ds-primary);
  color: var(--ds-primary-ink);
}
</style>
