<script setup lang="ts">
import { ref, computed, watch, nextTick, onBeforeUnmount } from 'vue'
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
  /** 轮号：轮锚点 id → 后端给的 turn_no（1-based）。所有轮号判定都读它。 */
  turnIndex: Record<string, number>
  /** 只显示会进上下文的消息。 */
  onlyInContext: boolean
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

// ── 折叠 / 展开 ─────────────────────────────────────────────────────────────
//
// 目录浮在消息列表右侧。展开显示内容，收起只剩右边的横条。
//
// 面板宽度**由内容决定**（`max-content`）：内容在就宽，内容没了就只剩横条宽，
// 且始终贴右 —— 所以横条那一列的位置在任何状态下都不动。
//
// 进出都给延迟、且**离开比进入长**：进入要快（用户已经表达意图了），离开要慢
// ——鼠标从横条挪进面板的途中会短暂离开根元素，没有余量的话面板会闪一下再弹
// 回来。250ms 足够穿过缝隙，又短到不会让人觉得「怎么还不收」。
const HOVER_IN_MS = 150
const HOVER_OUT_MS = 250

const expanded = ref(false)
let hoverTimer: ReturnType<typeof setTimeout> | null = null

function clearHoverTimer(): void {
  if (hoverTimer !== null) {
    clearTimeout(hoverTimer)
    hoverTimer = null
  }
}

function onEnter(): void {
  clearHoverTimer()
  hoverTimer = setTimeout(() => {
    expanded.value = true
    hoverTimer = null
  }, HOVER_IN_MS)
}

function onLeave(): void {
  clearHoverTimer()
  hoverTimer = setTimeout(() => {
    expanded.value = false
    hoverTimer = null
  }, HOVER_OUT_MS)
}

// 收起时清掉拖选：选区在面板里，面板一藏用户看不见它，
// 却还挂在那儿等下一次「排除至此」—— 那是会误伤的隐形状态。
watch(expanded, open => {
  if (!open) selectedIds.value = new Set()
})

onBeforeUnmount(clearHoverTimer)

/** 每条轮锚点的当前状态：手动标记优先，否则按窗口边界算。 */
const statuses = computed<Record<string, string>>(() => {
  const out: Record<string, string> = {}
  for (const m of props.messages) {
    const turnNo = props.turnIndex[m.id]
    if (turnNo === undefined) continue // 不是轮锚点
    if (m.action) {
      out[m.id] = m.action
    } else if (turnNo <= props.winFrom) {
      out[m.id] = 'exclude'
    } else if (turnNo <= props.winSummarize) {
      out[m.id] = 'summarize'
    } else {
      out[m.id] = 'original'
    }
  }
  return out
})

const userMessages = computed(() => {
  // 只列**轮锚点**（后端 `split_turns` 认的那些），不按 role 猜 ——
  // `role === 'user'` 里混着 `tool_result` 行，它们不是轮，列出来轮号就错位了。
  const anchors = props.messages.filter(m => props.turnIndex[m.id] !== undefined)
  // 「只看未排除」：把被排除的轮滤掉。
  if (!props.onlyInContext) return anchors
  return anchors.filter(m => statuses.value[m.id] !== 'exclude')
})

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

/** 这一行的轮号（后端口径）。不是轮锚点就退 0 —— 正常情况下不会出现。 */
function turnOf(msg: Message): number {
  return props.turnIndex[msg.id] ?? 0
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
  summarize: '简写',
  exclude: '排除',
}

/** 选中区间开头的轮号（1-based，后端口径）。 */
function selectedFirstTurn(): number {
  const nums = [...selectedIds.value]
    .map(id => props.turnIndex[id])
    .filter((n): n is number => n !== undefined)
  return nums.length ? Math.min(...nums) : 0
}

/**
 * 把「排除边界」设在选中范围的开头：这一轮以及更早的整轮排除。
 * 简写终点保持在原处（不小于新起点）。
 */
function excludeFromHere(): void {
  const from = selectedFirstTurn()
  if (!from) return
  emit('setWindows', from, Math.max(from, props.winSummarize))
}

/** 把「简写终点」设在选中范围的开头：这一轮及更早的简写，再往后保留原文。 */
function summarizeToHere(): void {
  const to = selectedFirstTurn()
  if (!to) return
  // 简写终点必须 > 排除边界，否则窗口里没有可简写的区间。选中范围比边界靠前时
  // 把排除边界一起收窄到 to-1。
  emit('setWindows', Math.min(props.winFrom, to - 1), to)
}
</script>

<template>
  <aside
    class="nav-panel"
    :class="{ expanded }"
    @mouseenter="onEnter"
    @mouseleave="onLeave"
  >
    <div class="nav-list" v-if="userMessages.length" ref="listEl">
      <div
        v-for="msg in userMessages"
        :key="msg.id"
        class="nav-item"
        :class="{ selected: selectedIds.has(msg.id) }"
        :data-msg-id="msg.id"
        :title="expanded
          ? '单击选中这一轮（再点取消）；按住拖到另一行 = 区间多选'
          : `第 ${turnOf(msg)} 轮 · ${statusLabel(statuses[msg.id] ?? 'original')}`"
        @mousedown="expanded && onItemDown($event, msg)"
      >
        <!-- 左列：序号 / 预览 / token / 状态，折叠时整块隐藏 -->
        <span class="nav-main">
          <span
            class="nav-index"
            :class="{ 'idx-exclude': turnOf(msg) <= winFrom, 'idx-summary': turnOf(msg) > winFrom && turnOf(msg) <= winSummarize }"
          >{{ turnOf(msg) }}</span>
          <span class="nav-preview">{{ getPreview(msg) }}</span>
          <span v-if="turnTokens[msg.id] !== undefined" class="nav-tokens" title="这一轮自身内容的 token 估算">{{ formatTokens(turnTokens[msg.id] ?? 0) }}</span>
          <span
            v-if="statuses[msg.id]"
            class="nav-status"
            :class="statuses[msg.id]"
          >{{ statusLabel(statuses[msg.id] ?? '') }}</span>
        </span>
        <!-- 右列：横条。永远在这一列，位置不随状态变 -->
        <span class="nav-bar" :class="statuses[msg.id] ?? 'original'"></span>
      </div>
    </div>
    <div v-else class="nav-empty">暂无用户消息</div>

    <!-- 拖选出来的区间：批量改标记。折叠时选中已被清空，不会渲染 -->
    <div v-if="selectedIds.size" class="nav-bulk">
      <span class="bulk-count">已选 {{ selectedIds.size }} 轮</span>
      <div class="bulk-btns">
        <button
          v-for="(label, key) in bulkLabel"
          :key="key"
          class="action-chip"
          :class="{ 'chip-warn': key === 'summarize', 'chip-danger': key === 'exclude' }"
          @click="applyBulk(key)"
        >{{ label }}</button>
        <button class="action-chip" title="清除标记" @click="applyBulk(null)">清除</button>
        <button class="action-chip" @click="selectedIds = new Set()">取消选择</button>
      </div>
    </div>

    <!-- 上下文窗口控制器 -->
    <div class="nav-controls">
      <span class="ctrl-total">
        <b>{{ winFrom }}</b> 前排除 ／ 简写止 <b>{{ winSummarize }}</b> ／ 共 <b>{{ totalTurns }}</b> 轮
      </span>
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
      ><Icon name="view" :size="13" /> {{ onlyInContext ? '全部' : '渲染视图' }}</button>
    </div>
  </aside>
</template>

<style scoped>
.nav-panel {
  /* 浮在消息区右侧。宽度由内容决定：展开是完整面板宽，收起只剩横条宽。 */
  position: absolute;
  top: 0;
  right: 10px;
  bottom: 0;
  z-index: 30;
  display: flex;
  flex-direction: column;
  width: max-content;
  max-width: min(640px, 60vw);
}

.nav-panel.expanded {
  background: var(--ds-surface);
  border-left: 1px solid var(--ds-border);
  border-radius: var(--ds-r-md) 0 0 var(--ds-r-md);
  box-shadow: var(--ds-shadow-float);
}

.nav-rail-head {
  display: flex;
  align-items: center;
  gap: 8px;
  padding: 16px;
  border-bottom: 1px solid var(--ds-border);
  flex-shrink: 0;
  font-size: 0.9rem;
  font-weight: 600;
  color: var(--ds-text-strong);
  white-space: nowrap;
}

.rail-count {
  margin-left: auto;
  font-size: 0.72rem;
  font-weight: 400;
  font-family: var(--ds-font-mono);
  color: var(--ds-text-dim);
}

.nav-list {
  flex: 1;
  overflow-y: auto;
  padding: 8px;
  display: flex;
  flex-direction: column;
  gap: 4px;
  /* 这些行是目录项，点/拖用来选轮次，不能让浏览器顺手选中文字 */
  user-select: none;
}

/* ── 行 ──────────────────────────────────────────────────────────────────
   固定高度 + 两列 flex：左边内容，右边横条。
   内容在就占宽度，内容没了（折叠）就只剩横条那一列 —— 面板跟着变窄，
   但横条贴着右边，所以位置一直不变。

   折叠时**不改 padding**：横条靠 `margin-left: auto` 贴右，一旦收掉
   左右内边距，横条离面板右沿的距离就和展开态对不上了。只隐藏内容即可。 */
.nav-item {
  display: flex;
  align-items: center;
  gap: 8px;
  height: 38px;
  /* 关键：不让 flex 容器压扁行高。不加这条的话，行数超过面板高度时
     每行会被均匀压扁，而不是出现滚动条 */
  flex-shrink: 0;
  padding: 0 0 0 10px;
  border-radius: var(--ds-r-sm);
  cursor: pointer;
  font-size: 0.82rem;
  color: var(--ds-text);
  transition: background 0.15s;
  border: 1px solid transparent;
}

.nav-panel:not(.expanded) .nav-item {
  cursor: default;
}

/* 左列：几个元素横排，定宽 260px；超出省略 */
.nav-main {
  display: flex;
  align-items: center;
  gap: 8px;
  width: 400px;
  flex-shrink: 0;
  overflow: hidden;
}

/* 折叠时只藏内容，别的都不动 */
.nav-panel:not(.expanded) .nav-main {
  display: none;
}

/* 折叠时这些块整体隐藏 */
.nav-panel:not(.expanded) .nav-empty,
.nav-panel:not(.expanded) .nav-controls {
  display: none;
}

/* 折叠时标题**占位但看不见**，不能用 display:none ——
   横条是按行流排下来的，标题一消失整列横条就整体上移，
   和展开态对不上，鼠标扫过去位置是飘的。
   用 visibility 保住高度，横条那一列在任何状态下都对齐。 */
.nav-panel:not(.expanded) .nav-rail-head {
  visibility: hidden;
  width: 0;
}

/* 折叠时横条是唯一的可视内容，鼠标图标给整块面板 */
.nav-panel:not(.expanded) {
  cursor: pointer;
}

/* 横条：靠右。`margin-left: auto` 把它顶到行尾 */
.nav-bar {
  width: 24px;
  height: 3px;
  border-radius: 2px;
  background: var(--ds-border-strong);
}

.nav-bar.exclude { background: var(--ds-danger); }
.nav-bar.summarize { background: var(--ds-warning); }
.nav-bar.keep { background: var(--ds-success); }

.nav-item:hover,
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
  max-width: 100%;
  min-width: 0;
  overflow-wrap: break-word;
}
.bulk-count {
  font-size: 0.72rem;
  color: var(--ds-text-soft);
  /* 轮次一多这行会很长，撑爆面板 —— 允许折行 */
  word-break: break-word;
}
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
