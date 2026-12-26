<script setup lang="ts">
import { ref, computed, watch, nextTick, onBeforeUnmount } from 'vue'
import { fetchSessionTurns, setMessageActions, type Message, type MessageAction, type TurnSummary } from '@/api/chat'
import { useChatSession } from '@/stores/session'

const props = defineProps<{
  messages: Message[]
  /** 只显示会进上下文的消息。 */
  onlyInContext: boolean
}>()

const emit = defineEmits<{
  scrollTo: [messageId: string]
  /** 切换「只看未排除」。 */
  toggleOnlyInContext: []
}>()

// 会话 store（`useChatSession` = Pinia store）
const session = useChatSession()

/** 导航项：场景与用户输入混排，后端给的。 */
const navItems = ref<TurnSummary[]>([])

/** 拉导航项。会话变了、消息变了都重拉。 */
async function refreshNav(): Promise<void> {
  try {
    navItems.value = await fetchSessionTurns(session.id!)
  } catch (e) {
    console.error('Failed to fetch session turns:', e)
  }
}

watch(
  () => [session.id, props.messages.length, session.winFrom, session.winSummarize],
  refreshNav,
  { immediate: true }
)

/** 面板里拖选中的消息 id。 */
const selectedIds = ref<Set<string>>(new Set())

/** 场景 / 用户开关：关着只显示场景行。 */
const showUserMessages = ref(false)

/** 渲染视图开关：绑定到 props.onlyInContext，改动时通知父级。 */
const ctxOnly = computed<boolean>({
  get: () => props.onlyInContext,
  set: () => emit('toggleOnlyInContext'),
})

/** 列表里显示的项：先按「只看场景」开关，再按「只看未排除」开关。 */
const visibleItems = computed(() => {
  const list = showUserMessages.value ? navItems.value : navItems.value.filter(t => t.kind === 'scene')
  return props.onlyInContext ? list.filter(t => statusOf(t) !== 'exclude') : list
})

watch(showUserMessages, () => { selectedIds.value = new Set() })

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

/** 每项的当前状态：后端算好的（手动标记优先，否则按窗口边界）。 */
function statusOf(t: TurnSummary): string {
  return t.action ?? 'original'
}

// 条数一变就把目录贴到底：从上往下是旧→新，最新那一项在最下面，
// 停在顶部看到的是最早的话。刷新灌入历史、发新消息、切「只看未排除」都走这里。
watch(
  () => visibleItems.value.length,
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

// ── 拖选（按住一行拖到另一行 = 区间多选）───────────────────────────────────
// 用自绘的选择条而不是 CSS `user-select`：这些行本来就是可点的目录项，
// 真去选文本会和点击打架。
const anchorIdx = ref<number | null>(null)

function idxOf(t: TurnSummary): number {
  return visibleItems.value.indexOf(t)
}

async function applyDrag(from: number, to: number): Promise<void> {
  const a = Math.min(from, to)
  const b = Math.max(from, to)
  selectedIds.value = new Set(visibleItems.value.slice(a, b + 1).map(t => t.message_id))
}

function onItemDown(e: MouseEvent, t: TurnSummary): void {
  if (e.button !== 0 || e.shiftKey) return
  e.preventDefault()
  const startX = e.clientX
  const startY = e.clientY
  const startIdx = idxOf(t)
  // 按下即选中这一行；已经只有它被选中 = 取消。preventDefault 会吃掉后面的
  // click 事件，所以选中必须在这里做，不能靠 @click。
  const already = selectedIds.value.size === 1 && selectedIds.value.has(t.message_id)
  selectedIds.value = already ? new Set() : new Set([t.message_id])
  anchorIdx.value = startIdx
  let moved = false
  const onMove = (ev: MouseEvent) => {
    if (!moved && Math.abs(ev.clientX - startX) + Math.abs(ev.clientY - startY) < 4) return
    moved = true
    const el = document.elementFromPoint(ev.clientX, ev.clientY) as HTMLElement | null
    const id = el?.closest('[data-msg-id]')?.getAttribute('data-msg-id')
    const idx = id ? visibleItems.value.findIndex(x => x.message_id === id) : -1
    if (idx >= 0) applyDrag(startIdx, idx)
  }
  const onUp = () => {
    window.removeEventListener('mousemove', onMove)
    window.removeEventListener('mouseup', onUp)
    anchorIdx.value = null
    if (!moved && !already) emit('scrollTo', t.message_id)
  }
  window.addEventListener('mousemove', onMove)
  window.addEventListener('mouseup', onUp)
}

/** 批量改标记。 */
async function applyBulk(action: MessageAction | null): Promise<void> {
  if (!selectedIds.value.size) return
  const ids = [...selectedIds.value]
  try {
    await setMessageActions(ids, action)
    await refreshNav()
  } catch (e) {
    console.error('Failed to set message actions:', e)
  }
}

/** 浮动操作窗的位置：贴在选区首行左侧。fixed 定位，不受列表 overflow 裁剪。 */
const actionsPos = ref<{ top: number; left: number } | null>(null)

/** 依据选区首行算浮窗坐标。已选中的行可能在滚动后不可见，那就用第一个还在列表里的。 */
function measureActions(): void {
  const ids = selectedIds.value
  if (!ids.size) { actionsPos.value = null; return }
  const rows = listEl.value?.querySelectorAll('.nav-item') ?? []
  for (const el of rows) {
    const id = el.getAttribute('data-msg-id')
    if (!id || !ids.has(id)) continue
    const rect = el.getBoundingClientRect()
    actionsPos.value = { top: rect.top + rect.height / 2, left: rect.left }
    return
  }
  actionsPos.value = null
}

watch(selectedIds, () => nextTick(measureActions))
watch(visibleItems, () => nextTick(measureActions))

const bulkLabel: Record<MessageAction, string> = {
  keep: '保留',
  summarize: '简写',
  exclude: '排除',
}

/** 选中项全是 user 时不显示窗口操作（窗口按场景边界，行是用户输入时点它没有意义）。 */
const hasSceneSelection = computed(() =>
  [...selectedIds.value].some(id => visibleItems.value.find(t => t.message_id === id)?.kind === 'scene'),
)

/** 选中项里最小的场景号。 */
function selectedFirstNumber(): number {
  const nums = [...selectedIds.value]
    .map(id => visibleItems.value.find(t => t.message_id === id)?.number)
    .filter((n): n is number => n !== undefined)
  return nums.length ? Math.min(...nums) : 0
}

/** 把「排除边界」设在选中范围的开头：这一场景及更早的整段排除。已排除至此则归零。 */
async function excludeFromHere(): Promise<void> {
  const from = selectedFirstNumber()
  if (!from) return
  const nextFrom = session.winFrom === from ? 0 : from
  await session.setWindowBounds(nextFrom, Math.max(nextFrom, session.winSummarize))
}

/** 把「简写终点」设在选中范围的开头：这一场景及更早的简写，再往后保留原文。已简写至此则归零。 */
async function summarizeToHere(): Promise<void> {
  const to = selectedFirstNumber()
  if (!to) return
  if (session.winSummarize === to) {
    await session.setWindowBounds(session.winFrom, 0)
    return
  }
  // 简写终点必须 > 排除边界，否则窗口里没有可简写的区间。选中范围比边界靠前时
  // 把排除边界一起收窄到 to-1。
  await session.setWindowBounds(Math.min(session.winFrom, to - 1), to)
}
</script>

<template>
  <aside
    class="nav-panel"
    :class="{ expanded }"
    @mouseenter="onEnter"
    @mouseleave="onLeave"
  >
    <div class="nav-list" v-if="visibleItems.length" ref="listEl">
      <div
        v-for="t in visibleItems"
        :key="t.message_id"
        class="nav-item"
        :class="{ selected: selectedIds.has(t.message_id) }"
        :data-msg-id="t.message_id"
        :title="expanded
          ? '单击选中（再点取消）；按住拖到另一行 = 区间多选'
          : `${statusLabel(statusOf(t))}`"
        @mousedown="expanded && onItemDown($event, t)"
      >
        <!-- 左列：序号 / 文字 / token / 状态，折叠时整块隐藏 -->
        <span class="nav-main">
          <span
            v-if="t.kind === 'scene'"
            class="nav-index"
            :class="{ 'idx-exclude': statusOf(t) === 'exclude', 'idx-summary': statusOf(t) === 'summarize' }"
          >{{ t.number }}</span>
          <span class="nav-preview">{{ t.text }}</span>
          <span v-if="t.tokens" class="nav-tokens" title="这一项自身内容的 token 估算">{{ formatTokens(t.tokens) }}</span>
          <span class="nav-status" :class="statusOf(t)">{{ statusLabel(statusOf(t)) }}</span>
        </span>
        <!-- 右列：横条。永远在这一列，位置不随状态变 -->
        <span class="nav-bar" :class="statusOf(t)"></span>
      </div>
    </div>
    <div v-else class="nav-empty">暂无消息</div>

    <!-- 浮窗：选中任意行时在该行左侧浮出。fixed 定位，不受 .nav-list 的 overflow 裁剪 -->
    <div
      v-if="actionsPos"
      class="nav-actions"
      :style="{ top: `${actionsPos.top}px`, left: `${actionsPos.left}px` }"
      @mousedown.stop
    >
      <span class="bulk-count">已选 {{ selectedIds.size }} 项</span>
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
      <span class="ctrl-total">
        <b>{{ session.winFrom }}</b> 前排除 ／ 简写止 <b>{{ session.winSummarize }}</b> ／ 共 <b>{{ navItems.length }}</b> 项
      </span>
      <div v-if="hasSceneSelection" class="bulk-btns">
        <button
          class="action-chip chip-danger"
          title="选中项的最早场景及更早的整段排除"
          @click="excludeFromHere"
        >排除至此</button>
        <button
          class="action-chip chip-warn"
          title="选中范围的第一轮及更早的简写，再往后保留原文"
          @click="summarizeToHere"
        >简写至此</button>
      </div>
    </div>

    <!-- 上下文窗口控制器 -->
    <div class="nav-controls">
      <div style="display:flex;width: 100%;gap: 12px">
        <el-switch v-model="showUserMessages" size="small" title="显示用户消息"
            active-text="用户消息"
            inactive-text="仅场景"
         />
        <el-switch v-model="ctxOnly" size="small" title="渲染视图"
            active-text="渲染视图"
            inactive-text="全部"
        />
      </div>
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

/* 浮动操作窗：贴着选区首行左侧。fixed 脱离 .nav-list 的 overflow 裁剪。
   translate(-100%) 把自身推到行左边缘之外；margin-left 再往左让出一点距离。 */
.nav-actions {
  position: fixed;
  z-index: 40;
  transform: translate(-100%, -50%);
  margin-left: -100px;
  background: var(--ds-surface);
  border: 1px solid var(--ds-border);
  border-radius: var(--ds-r-md);
  box-shadow: var(--ds-shadow-float);
  padding: 8px 10px;
  display: flex;
  flex-direction: column;
  gap: 6px;
  max-width: 320px;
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
</style>
