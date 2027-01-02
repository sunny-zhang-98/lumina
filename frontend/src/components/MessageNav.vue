<script setup lang="ts">
import { ref, computed, watch, nextTick, onBeforeUnmount } from 'vue'
import { fetchSessionTurns, setMessageActions, type Message, type MessageAction, type SceneSummary, type TurnSummary } from '@/api/chat'
import { useChatSession } from '@/stores/session'

const props = defineProps<{
  messages: Message[]
  /** 只显示会进上下文的消息。 */
  onlyInContext: boolean
  /** 目录里是否显示用户轮（关了只显示场景行）。 */
  showUserMessages: boolean
  /** 当前视口顶部那条消息的 id，用于高亮导航里对应项。 */
  activeMessageId: string
}>()

const emit = defineEmits<{
  scrollTo: [messageId: string]
  /** 切换「只看未排除」。 */
  toggleOnlyInContext: []
  /** 切换「仅场景 / 用户消息」。 */
  toggleShowUserMessages: []
}>()

// 会话 store（`useChatSession` = Pinia store）
const session = useChatSession()

/** 场景列表（二级结构，后端给的）：一层场景、一层它名下的用户轮。 */
const scenes = ref<SceneSummary[]>([])

/** 拉场景列表。会话变了、消息变了都重拉。 */
async function refreshNav(): Promise<void> {
  try {
    scenes.value = await fetchSessionTurns(session.id!)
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

/** 场景 / 用户开关：关着只显示场景行。绑到 props，改动时通知父级（走 URL）。 */
const usersOn = computed<boolean>({
  get: () => props.showUserMessages,
  set: () => emit('toggleShowUserMessages'),
})

/** 渲染视图开关：绑定到 props.onlyInContext，改动时通知父级。 */
const ctxOnly = computed<boolean>({
  get: () => props.onlyInContext,
  set: () => emit('toggleOnlyInContext'),
})

/** 列表里显示的场景：先按「只看未排除」开关（按场景判，整棵子树一起藏），
 *  再按「仅场景 / 用户消息」开关裁剪各自名下的用户轮。 */
const visibleScenes = computed<SceneSummary[]>(() => {
  const list = ctxOnly.value ? scenes.value.filter(s => statusOf(s) !== 'exclude') : scenes.value
  if (usersOn.value) return list
  return list.map(s => ({ ...s, turns: [] }))
})

/** 列表里显示的行（场景 + 展开的用户轮），拖选 / 逐行渲染都用它。 */
const visibleRows = computed<{ kind: 'scene' | 'user'; item: SceneSummary | TurnSummary; scene: SceneSummary }[]>(() => {
  const rows: { kind: 'scene' | 'user'; item: SceneSummary | TurnSummary; scene: SceneSummary }[] = []
  for (const s of visibleScenes.value) {
    rows.push({ kind: 'scene', item: s, scene: s })
    for (const t of s.turns) rows.push({ kind: 'user', item: t, scene: s })
  }
  return rows
})

watch(usersOn, () => { selectedIds.value = new Set() })

// 选中的行被排除掉（从列表里消失）后，选区要跟着清掉 → 卡片自动消失，
// 但面板本身仍在（鼠标还停在那儿，不该整个收起来）。
watch(visibleRows, rows => {
  if (!selectedIds.value.size) return
  const alive = new Set(rows.map(r => r.item.message_id))
  const next = new Set([...selectedIds.value].filter(id => alive.has(id)))
  if (next.size !== selectedIds.value.size) selectedIds.value = next
})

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
function statusOf(t: SceneSummary | TurnSummary): string {
  return t.action ?? 'original'
}

/** 实际生效的处置（导航横条上色）：用户轮用后端算的 `effective`，
 *  场景没有这个概念，退回它自己的状态。 */
function effectiveOf(t: SceneSummary | TurnSummary): string {
  return 'effective' in t ? t.effective : statusOf(t)
}

/** 一个场景下的所有行：场景自己 + 它的用户轮。模板里要渲染两遍（中列、右列）。 */
type NavRow = { kind: 'scene' | 'user'; item: SceneSummary | TurnSummary }

function groupRows(s: SceneSummary): NavRow[] {
  return [
    { kind: 'scene', item: s },
    ...s.turns.map(t => ({ kind: 'user' as const, item: t })),
  ]
}

/** 这一行是不是当前视口正在显示的那条消息（消息列表里的当前条是这条，或其所属的轮）。 */
function isActive(row: NavRow): boolean {
  return !!props.activeMessageId && row.item.message_id === props.activeMessageId
}

// 条数一变就把目录贴到底：从上往下是旧→新，最新那一项在最下面，
// 停在顶部看到的是最早的话。刷新灌入历史、发新消息、切「只看未排除」都走这里。
watch(
  () => visibleRows.value.length,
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
    case 'exclude': return '过滤'
    case 'prune': return '清理'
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

function idxOf(t: SceneSummary | TurnSummary): number {
  return visibleRows.value.findIndex(r => r.item.message_id === t.message_id)
}

async function applyDrag(from: number, to: number): Promise<void> {
  const a = Math.min(from, to)
  const b = Math.max(from, to)
  selectedIds.value = new Set(visibleRows.value.slice(a, b + 1).map(r => r.item.message_id))
}

function onItemDown(e: MouseEvent, t: SceneSummary | TurnSummary): void {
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
    const idx = id ? visibleRows.value.findIndex(x => x.item.message_id === id) : -1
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
    // 标记改了，上下文视图跟着变 —— 顶部「上下文」读数要同步刷新。
    void session.refreshContextTokens()
  } catch (e) {
    console.error('Failed to set message actions:', e)
  }
}

/** 卡片贴着选中的那一行：算它相对面板顶部的偏移（中心对齐该行中心）。 */
const cardTop = ref(0)

function measureCard(): void {
  const ids = selectedIds.value
  if (!ids.size) { cardTop.value = 0; return }
  const rows = listEl.value?.querySelectorAll('.nav-item') ?? []
  for (const el of rows) {
    const id = el.getAttribute('data-msg-id')
    if (!id || !ids.has(id)) continue
    const rect = el.getBoundingClientRect()
    const panelRect = el.closest('.nav-panel')?.getBoundingClientRect()
    if (panelRect) {
      cardTop.value = rect.top + rect.height / 2 - panelRect.top
      return
    }
  }
  cardTop.value = 0
}

watch(selectedIds, () => nextTick(measureCard))
watch(visibleRows, () => nextTick(measureCard))
// 列表滚动时卡片也要跟着行走
watch(listEl, el => {
  if (el) el.addEventListener('scroll', measureCard, { passive: true })
})

const bulkLabel: Record<MessageAction, string> = {
  keep: '保留',
  summarize: '简写',
  exclude: '过滤',
  prune: '清理',
}

// ── 跟随滚动：当前视口那条消息在导航里高亮，并把它滚进导航的可见范围 ──
watch(
  () => props.activeMessageId,
  id => {
    if (!id) return
    nextTick(() => {
      const el = listEl.value?.querySelector<HTMLElement>(`.nav-item[data-msg-id="${id}"]`)
      el?.scrollIntoView({ block: 'nearest' })
    })
  },
)

/** 选中项里有没有场景行（窗口按场景边界，只选了用户轮时点它没有意义）。 */
const hasSceneSelection = computed(() =>
  visibleRows.value.some(r => r.kind === 'scene' && selectedIds.value.has(r.item.message_id)),
)

/** 选中项里最小的场景号（用户轮取它所属场景的号）。 */
function selectedFirstNumber(): number {
  const nums = visibleRows.value
    .filter(r => selectedIds.value.has(r.item.message_id))
    .map(r => r.scene.number)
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
    <!-- 左列：选中时的操作卡片。平时宽 0 不显示，选中才撑开 ——
         跟着选中的行垂直居中，高度随内容不撑满；
         它在面板里，所以鼠标停在上面不会掉出面板导致整块收起 -->
    <div class="nav-actions" :class="{ show: !!selectedIds.size }" @mousedown.stop>
      <div class="nav-actions-card" v-if="selectedIds.size" :style="{ top: `${cardTop}px` }">
        <span class="bulk-count">已选 {{ selectedIds.size }} 项</span>
        <div class="bulk-btns">
          <button
            v-for="(label, key) in bulkLabel"
            :key="key"
            class="action-chip"
            :class="{ 'chip-warn': key === 'summarize', 'chip-danger': key === 'exclude', 'chip-muted': key === 'prune' }"
            v-show="key !== 'prune' || hasSceneSelection"
            @click="applyBulk(key)"
          >{{ label }}</button>
          <button class="action-chip" title="清除标记" @click="applyBulk(null)">清除</button>
          <button class="action-chip" @click="selectedIds = new Set()">取消选择</button>
        </div>
        <span class="ctrl-total">
          <b>{{ session.winFrom }}</b> 前排除 ／ 简写止 <b>{{ session.winSummarize }}</b> ／ 共 <b>{{ scenes.length }}</b> 个场景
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
    </div>

    <!-- 右列：导航本体 -->
    <div class="nav-body">
    <div class="nav-list" v-if="visibleRows.length" ref="listEl">
      <!-- 每个场景是一行「三列」：
           左列 = 序号圆 + 竖线（占固定宽度）
           中列 = 场景行 + 它名下所有用户行，用同一个类 `nav-item`
           右列 = 每行的小横条，独立一列 -->
      <div v-for="s in visibleScenes" :key="s.message_id" class="nav-group">
        <div class="nav-group-row">
          <!-- 左列：上面序号圆，下面竖线 -->
          <div class="nav-gutter">
            <span
              class="nav-index"
              :class="{ 'idx-exclude': statusOf(s) === 'exclude', 'idx-summary': statusOf(s) === 'summarize', 'idx-prune': statusOf(s) === 'prune' }"
            >{{ s.number }}</span>
            <span v-if="s.turns.length" class="nav-thread" :class="statusOf(s)"></span>
          </div>

          <!-- 中列：场景行 + 用户行，同一个模板、同一个类 -->
          <div class="nav-cols">
            <div
              v-for="row in groupRows(s)"
              :key="row.item.message_id"
              class="nav-item"
              :class="{
                selected: selectedIds.has(row.item.message_id),
              }"
              :data-msg-id="row.item.message_id"
              :title="expanded
                ? '单击选中（再点取消）；按住拖到另一行 = 区间多选'
                : `${statusLabel(statusOf(row.item))}`"
              @mousedown="expanded && onItemDown($event, row.item)"
            >
              <span class="nav-main">
                <span class="nav-preview">{{ row.item.text }}</span>
                <span v-if="row.item.tokens" class="nav-tokens" :title="row.kind === 'scene' ? '整个场景的 token 合计' : '这一项自身内容的 token 估算'">{{ formatTokens(row.item.tokens) }}</span>
                <span class="nav-status" :class="statusOf(row.item)">{{ statusLabel(statusOf(row.item)) }}</span>
              </span>
            </div>
          </div>

          <!-- 右列：每行一根小横条，独立一列，位置不随状态变 -->
          <div class="nav-bars">
            <span
              v-for="row in groupRows(s)"
              :key="row.item.message_id"
              class="nav-bar"
              :class="[effectiveOf(row.item), { 'bar-current': isActive(row) }]"
            ></span>
          </div>
        </div>
      </div>
    </div>
    <div v-else class="nav-empty">暂无消息</div>

    <!-- 上下文窗口控制器 -->
    <div class="nav-controls">
      <div style="display:flex;width: 100%;gap: 12px">
        <el-switch v-model="usersOn" size="small" title="显示用户消息"
            active-text="用户消息"
            inactive-text="仅场景"
         />
        <el-switch v-model="ctxOnly" size="small" title="渲染视图"
            active-text="渲染视图"
            inactive-text="全部"
        />
      </div>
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
  /* 左卡片 + 右导航：卡片那一列占了宽，鼠标停在那里不会掉出面板 → 面板不会自己收起 */
  width: max-content;
  max-width: min(900px, 80vw);
}

/* 一层「底板」只在导航那一列，卡片列下面留空（透明） */
.nav-panel.expanded {
  background: transparent;
  box-shadow: none;
}

.nav-panel.expanded .nav-body {
  background: var(--ds-surface);
  border-left: 1px solid var(--ds-border);
  border-radius: var(--ds-r-md) 0 0 var(--ds-r-md);
  box-shadow: var(--ds-shadow-float);
}

/* 左列：选中时的操作卡片。平时不显示（宽度 0），选中后撑开，把导航整个往左推。
   高度不撑满：卡片是跟随选中的行走的，靠 `align-self: center` + 下面算出的 top 定位。 */
.nav-actions {
  flex-shrink: 0;
  width: 0;
  display: flex;
  flex-direction: column;
  gap: 6px;
  transition: width 0.12s;
  position: relative;
  /* 不设 align-self: stretch 以外的值 —— 卡片是 absolute，top 是按「相对面板的偏移」
     算的，所以 .nav-actions 必须铺满面板高度，否则定位基准对不上 */
  align-self: stretch;
}

.nav-actions.show {
  /* flex-basis 撑到 240px：父级 .nav-panel 是 width: max-content，
     子项的 flex-basis 才参与「内容宽度」的计算，光写 width 不算 */
  flex: 0 0 240px;
  border-right: 1px solid var(--ds-border);
  /* 卡片不背景、不加底 —— 就是要透明，鼠标下面透出导航的底色 */
  background: transparent;
}

/* 卡片本体：高度随内容（不撑满），垂直居中贴着选中的那一行。
   底色在卡片自己身上（面板已透明）。 */
.nav-actions-card {
  position: absolute;
  left: 0;
  right: 0;
  transform: translateY(-50%);
  background: var(--ds-surface);
  border: 1px solid var(--ds-border);
  border-radius: var(--ds-r-md);
  box-shadow: var(--ds-shadow-float);
  padding: 8px 10px;
  display: flex;
  flex-direction: column;
  gap: 6px;
}

/* 右列：导航本体（列表 + 底部开关） */
.nav-body {
  display: flex;
  flex-direction: column;
  width: max-content;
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

/* 一个场景：一行两列（左 gutter / 右内容） */
.nav-group {
  display: flex;
  flex-direction: column;
  flex-shrink: 0;
}

.nav-group-row {
  display: flex;
  align-items: stretch;
  gap: 8px;
}

/* 左列：上面是序号圆（第一行），下面是贯穿所有用户行的竖线 */
.nav-gutter {
  flex-shrink: 0;
  width: 20px;
  display: flex;
  flex-direction: column;
  align-items: center;
}

/* 竖线：撑满 gutter 剩余高度（= 场景行以下的所有用户行），颜色跟场景 */
.nav-thread {
  flex: 1;
  width: 2px;
  margin: 2px 0;
  background: var(--ds-border-strong);
}

.nav-thread.exclude { background: var(--ds-danger); }
.nav-thread.summarize { background: var(--ds-warning); }
.nav-thread.keep { background: var(--ds-success); }

/* 右列：每行一根小横条，独立一列。行距与 .nav-cols 一致（gap 4px + 行高 38px） */
.nav-bars {
  flex-shrink: 0;
  display: flex;
  flex-direction: column;
  gap: 4px;
  justify-content: flex-start;
  padding-right: 4px;
}

.nav-bars > .nav-bar {
  height: 38px;
  width: 24px;
  display: flex;
  align-items: center;
}

.nav-bars > .nav-bar::after {
  content: '';
  display: block;
  width: 24px;
  height: 3px;
  border-radius: 2px;
  background: var(--ds-border-strong);
}

.nav-bars > .nav-bar.exclude::after,
.nav-bars > .nav-bar.drop::after { background: var(--ds-danger); }
.nav-bars > .nav-bar.summarize::after { background: var(--ds-warning); }
.nav-bars > .nav-bar.keep::after,
.nav-bars > .nav-bar.original::after { background: var(--ds-success); }
.nav-bars > .nav-bar.prune::after { background: rgb(139, 92, 246); }

/* 中列：场景行 + 用户行，同一个类、同一个宽度 */
.nav-cols {
  flex: 1;
  min-width: 0;
  display: flex;
  flex-direction: column;
  gap: 4px;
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

.nav-item:hover,
.nav-item.selected {
  background: var(--ds-primary-bg);
  border-color: var(--ds-primary);
}

/* 当前视口正在显示的那条：只加粗最右侧的小横条，行本身不做任何样式 */
.nav-bars > .nav-bar.bar-current::after {
  height: 6px;
  width: 30px;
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
.action-chip.chip-muted {
  border-color: rgb(139, 92, 246);
  color: rgb(139, 92, 246);
}
.action-chip.chip-muted:hover:not(:disabled) {
  background: rgba(139, 92, 246, 0.14);
}
.action-chip.chip-accent {
  border-color: var(--ds-primary);
  color: var(--ds-primary);
}
.action-chip.chip-accent:hover:not(:disabled) {
  background: var(--ds-primary-bg);
}

/* 场景序号圆：在左列（gutter）第一行，和第一行 nav-item 垂直居中 */
.nav-index {
  flex-shrink: 0;
  width: 20px;
  height: 20px;
  margin: 9px 0;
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
.nav-index.idx-prune {
  background: rgba(139, 92, 246, 0.14);
  color: rgb(139, 92, 246);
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

.nav-status.prune {
  background: rgba(139, 92, 246, 0.14);
  border: 1px solid rgb(139, 92, 246);
  color: rgb(139, 92, 246);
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
