<script setup lang="ts">
/**
 * 目标图 —— 从左到右的 DAG（vue-flow + elkjs）。
 *
 * 目标节点 + depend 边；方向节点按「叶子目标 → 方向」挂靠关系展开（可开关）。
 * 行动节点按需就地展开。点节点弹右侧面板。
 */
import { computed, nextTick, onMounted, ref, shallowRef, watch } from 'vue'
import { useRoute, useRouter, type LocationQuery } from 'vue-router'
import { VueFlow, useVueFlow, type Edge, type EdgeChange, type Node, type NodeChange } from '@vue-flow/core'
import { MiniMap } from '@vue-flow/minimap'
import '@vue-flow/minimap/dist/style.css'
import '@vue-flow/core/dist/style.css'
import '@vue-flow/core/dist/theme-default.css'
import { getGoalGraph, getGoal, addGoalDep, removeGoalDep, deleteGoal, setGoalParent, promoteGoalSibling, type GoalGraph, type ExpGoal } from '@/api/experience-graph'
import { layoutLR } from '@/composables/useGoalLayout'
import { useGoalLayer } from '@/composables/useGoalLayer'
import {
  FALLBACK_SIZE,
  buildDepMap,
  focusSet,
  hiddenByCollapse,
  measureNodes,
  outermostVisible,
  type Size,
} from '@/composables/goalGraph'
import { useCommands } from '@/composables/useCommands'
import { useModal } from '@/composables/useModalScope'
import GoalNode from '@/components/goals/GoalNode.vue'
import GoalModal from '@/components/goals/GoalModal.vue'
import GoalListView from '@/components/goals/GoalListView.vue'
import GoalReadyList from '@/components/goals/GoalReadyList.vue'
import CommandPalette, { type PaletteItem } from '@/components/CommandPalette.vue'

/** 目标节点 / 行动节点各自的数据形状（`data` 是 VueFlow 唯一放业务字段的地方）。 */
interface GoalNodeData {
  title: string
  status: string
  description: string
  time_cost: number
  money_cost: number
  urgency: number | null
  importance: number | null
  difficulty: number | null
  hasUpstream: boolean
  collapsed: boolean
  upstreamCount: number
  /** 直接子目标数（>0 显示 ⊞N 角标） */
  childCount: number
}
type GraphNode = Node<GoalNodeData>

const nodes = shallowRef<GraphNode[]>([])
const edges = shallowRef<Edge[]>([])
const error = ref('')
const ready = ref(false)

const graph = ref<GoalGraph | null>(null)
const route = useRoute()
const router = useRouter()

/** 层级导航（当前层 / 面包屑 / 进入子图 / 返回），换层后重新拉图。 */
const {
  currentParentId,
  breadcrumb,
  visibleCrumbs,
  goToLayer,
  goUp,
  enterSubgraph,
  clickCrumb,
} = useGoalLayer(() => {
  resetLayerState()
  return load()
})

/** 展开开关：不隐藏已完成。纯 bool，URL 只在读写 query 时转换。 */
const hideDoneGoals = ref(readToggles(route.query).hideDoneGoals)

/** 展示模式：图 / 列表（当层）/ 可执行（跨层，按就绪判定排序）。 */
type ViewMode = 'graph' | 'list' | 'ready'
const VIEW_MODES: ViewMode[] = ['graph', 'list', 'ready']
const VIEW_LABEL: Record<ViewMode, string> = { graph: '图', list: '列表', ready: '可执行' }
const viewMode = ref<ViewMode>(
  route.query.view === 'list' ? 'list' : route.query.view === 'ready' ? 'ready' : 'graph',
)

function setViewMode(m: ViewMode): void {
  if (viewMode.value === m) return
  viewMode.value = m
  router.replace({
    query: { ...route.query, view: m === 'graph' ? undefined : m },
  })
}

/** 轮换 图 → 列表 → 可执行 → 图。 */
function cycleViewMode(): void {
  const i = VIEW_MODES.indexOf(viewMode.value)
  const next = VIEW_MODES[(i + 1) % VIEW_MODES.length] ?? 'graph'
  setViewMode(next)
}

/** 从 URL query 读回开关状态（query 只有字符串，转换集中在这里）。 */
function readToggles(q: LocationQuery): { hideDoneGoals: boolean } {
  return { hideDoneGoals: q.hideDoneGoal === 'true' }
}

/** 把开关状态序列化成 query（读回来的逆过程，转换只在这一处）。 */
function writeToggles(): Record<string, string> {
  return {
    hideDoneGoal: String(hideDoneGoals.value),
  }
}
/** 弹窗实例号。 */
const goalModal = ref<InstanceType<typeof GoalModal> | null>(null)

/** 已折叠的目标：它的上游（它依赖的节点）被收起。 */
const collapsed = ref<Set<number>>(new Set())

/** 上一轮渲染后量到的节点实际尺寸：nodeId → {width,height}。 */
const measured = new Map<string, Size>()

/** 量当前画布上每个节点的真实外框尺寸。 */
function measureNodesOnCanvas(): void {
  measureNodes(document.querySelector('.graph-canvas'), measured)
}

/** 组装所有节点 + 边（按开关），再交给 elk 布局。 */
async function build(repass = 0): Promise<void> {
  if (!graph.value) return
  const g = graph.value

  // 尺寸优先用上轮实测值，没有才退回估算 —— ELK 不知道真实渲染尺寸，
  // 喂错的宽高会让算出的坐标和实际卡片对不上（窄节点被当 180 宽，右侧留大空）。
  const sized = (id: string): { id: string; width: number; height: number } => ({
    id,
    ...(measured.get(id) ?? FALLBACK_SIZE[id.charAt(0)]!),
  })

  // 过滤：已完成的目标 / 行动。目标被隐藏时，挂在它下面的行动也一起隐，
  // 依赖边只在两端都还在时保留，否则会画出悬空箭头。
  const doneFiltered = hideDoneGoals.value ? g.goals.filter((go) => go.status !== 'done') : g.goals
  // 搜索：只留标题命中项（不参与折叠/专注，直接在结果里找）
  const allGoalIds = new Set(doneFiltered.map((go) => go.id))
  // 折叠：把折叠点独占的上游收起
  const deps = buildDepMap(g.edges)
  const folded = hiddenByCollapse(allGoalIds, deps, collapsed.value, focusGoalId.value !== null)
  // 专注模式：只留专注集里的目标（折叠的隐藏集合不再起作用，专注本身就窄）
  const focused = focusSet(deps, focusGoalId.value)
  const visibleGoals = doneFiltered.filter((go) => !folded.has(go.id) && (!focused || focused.has(go.id)))
  const visibleIds = new Set(visibleGoals.map((go) => go.id))

  const rawNodes: { id: string; width: number; height: number }[] = visibleGoals.map((go) => sized(`g${go.id}`))
  const rawEdges: { source: string; target: string }[] = []
  for (const [goalId, dependsOn] of g.edges) {
    if (!visibleIds.has(goalId)) continue
    // 前置可见：直接连。前置被折叠藏起来：沿折叠区域往外找仍可见的祖先，补一条直达边。
    const targets = visibleIds.has(dependsOn) ? [dependsOn] : outermostVisible(dependsOn, visibleIds, deps)
    for (const src of targets) rawEdges.push({ source: `g${src}`, target: `g${goalId}` })
  }

  const pos = await layoutLR(rawNodes, rawEdges, { nodeGap: 80, layerGap: 120 })
  const posMap = new Map(pos.map((p) => [p.id, p]))

  const out: Node[] = visibleGoals.map((go) => ({
    id: `g${go.id}`,
    type: 'goal',
    position: { x: posMap.get(`g${go.id}`)?.x ?? 0, y: posMap.get(`g${go.id}`)?.y ?? 0 },
    data: {
      title: go.title,
      status: go.status,
      description: go.description,
      time_cost: go.time_cost,
      money_cost: go.money_cost,
      urgency: go.urgency,
      importance: go.importance,
      difficulty: go.difficulty,
      /** 有直接依赖 → 可折叠（与更深层依赖无关） */
      hasUpstream: (deps.get(go.id)?.length ?? 0) > 0,
      collapsed: collapsed.value.has(go.id),
      /** 上游数：直接依赖数 */
      upstreamCount: deps.get(go.id)?.length ?? 0,
      /** 直接子目标数：>0 显示 ⊞N，双击可进入子图 */
      childCount: go.child_count ?? 0,
    },
  }))


  nodes.value = out
  const newEdges = rawEdges.map((e, i) => ({
    id: `e${i}`,
    source: e.source,
    target: e.target,
    type: 'default',
  }))
  edges.value = newEdges as Edge[]

  // 渲染完成后量一次真实尺寸；和上轮不一样就再排一次（最多一轮，防止抖动死循环）。
  await nextTick()
  const before = new Map(measured)
  measureNodesOnCanvas()
  if (repass < 1 && sizesChanged(before)) await build(repass + 1)
}

/** 量到的尺寸是否比上一版有变化（新增节点或有节点变大变小）。 */
function sizesChanged(before: Map<string, { width: number; height: number }>): boolean {
  if (before.size !== measured.size) return true
  for (const [id, s] of measured) {
    const b = before.get(id)
    if (!b || Math.abs(b.width - s.width) > 1 || Math.abs(b.height - s.height) > 1) return true
  }
  return false
}

/** 首次加载：拉当前层的图数据 + 建图。 */
async function load(): Promise<void> {
  try {
    graph.value = await getGoalGraph(currentParentId.value)
    breadcrumb.value = graph.value.breadcrumb
    await build()
    ready.value = true
  } catch (e) {
    error.value = (e as Error).message
  }
}

/** 换层后要清掉的临时状态：折叠集合、选中项。 */
function resetLayerState(): void {
  collapsed.value = new Set()
  selectedGoalId.value = null
  selectedDep.value = null
}

/** 切换开关后重跑布局。 */
async function relayout(): Promise<void> {
  // 用 ref 的当前值拼 query，不掺 route.query —— route.query 是异步更新的，
  // 连续拨开关时会读到上一轮的旧值，把别的开关一起写回错误状态。
  await router.replace({
    query: {
      ...route.query,
      ...writeToggles(),
    },
  })
  await build()
}

/** 折叠 / 展开某目标的上游。 */
async function toggleCollapse(goalId: number): Promise<void> {
  const next = new Set(collapsed.value)
  if (next.has(goalId)) next.delete(goalId)
  else next.add(goalId)
  collapsed.value = next
  await build()
}

/** 当前选中的目标 id：点击选中，铅笔编辑；新建行动时挂靠到它。 */
const selectedGoalId = ref<number | null>(null)

/** 专注模式：只显示该目标及其全部上游依赖（传递闭包），null = 关闭。 */
const focusGoalId = ref<number | null>(null)

/** 进入专注前的完整图坐标快照（nodeId → position），退出时原样还原。 */
let savedLayout: Map<string, { x: number; y: number }> | null = null

/** 让画布把给定的节点铺满居中；不传则全部。 */
const { fitView } = useVueFlow()

/** 切换专注模式：进专注存快照、出专注还原，并各自居中。 */
async function setFocus(id: number | null): Promise<void> {
  const next = focusGoalId.value === null ? id : null
  if (next !== null && savedLayout === null) {
    const pairs: [string, { x: number; y: number }][] = []
    for (const n of nodes.value) pairs.push([String(n.id), { x: n.position.x, y: n.position.y }])
    savedLayout = new Map(pairs)
  }
  focusGoalId.value = next
  await build()
  await nextTick()
  if (next !== null) {
    // 专注：只框住专注集里的节点
    const ids = nodes.value.map((n) => n.id)
    fitView({ nodes: ids, padding: 0.2, duration: 300 })
  } else if (savedLayout) {
    // 退出：还原快照坐标，不再重排，避免位置跳动
    nodes.value = nodes.value.map((n) => {
      const p = savedLayout?.get(n.id)
      return p ? { ...n, position: { ...p } } : n
    })
    savedLayout = null
    await nextTick()
    fitView({ padding: 0.1, duration: 300 })
  }
}

/** 点节点 → 选中目标（铅笔编辑）。 */
function onNodeClick(payload: { node: Node }): void {
  const id = String(payload.node.id)
  selectedGoalId.value = id.charAt(0) === 'g' ? Number(id.slice(1)) : null
}

/** 当前选中的依赖边（点边选中）：`{parent, child}`（来源 → 目标）；null = 没选边。 */
const selectedDep = ref<{ parent: number; child: number } | null>(null)

/** 点依赖边 → 选中它（目标间依赖边才可选）。 */
function onEdgeClick(payload: { edge: Edge }): void {
  const s = String(payload.edge.source)
  const t = String(payload.edge.target)
  if (s[0] !== 'g' || t[0] !== 'g') return
  // 边画作 A(source) → B(target)；改成嵌套时 A 当父、B 进 A 的子图
  selectedDep.value = { parent: Number(s.slice(1)), child: Number(t.slice(1)) }
}

/** 把选中的依赖边改成嵌套：B（target）成为 A（source）的子目标，删掉这条依赖边。 */
async function depToParent(): Promise<void> {
  const dep = selectedDep.value
  if (!dep) return
  error.value = ''
  try {
    await setGoalParent(dep.child, dep.parent)
    await removeGoalDep(dep.child, dep.parent)
    selectedDep.value = null
    await load()
  } catch (e) {
    error.value = (e as Error).message
  }
}

/** 把选中的目标提到父同级，并让父依赖它（事务，前端重拉图）。 */
async function promoteSibling(): Promise<void> {
  const id = selectedGoalId.value
  if (id === null) return
  error.value = ''
  try {
    await promoteGoalSibling(id)
    selectedGoalId.value = null
    await load()
  } catch (e) {
    error.value = (e as Error).message
  }
}

/** 拖动中被悬停的「落点目标」id（松手即成为它的子目标）；null = 无。 */
const dropTargetId = ref<number | null>(null)

/** 拖动中：用被拖节点的矩形去找与它重叠的另一个目标节点，作为投放目标。 */
function onNodeDrag(p: { node: Node }): void {
  const src = String(p.node.id)
  if (src[0] !== 'g') {
    dropTargetId.value = null
    return
  }
  const me = Number(src.slice(1))
  const dragged = document.querySelector<HTMLElement>(`.vue-flow__node[data-id="${src}"]`)
  if (!dragged) {
    dropTargetId.value = null
    return
  }
  const a = dragged.getBoundingClientRect()
  let bestId: number | null = null
  let bestArea = 0
  document.querySelectorAll<HTMLElement>('.vue-flow__node').forEach((el) => {
    const id = el.dataset.id
    if (!id || id[0] !== 'g' || id === src) return
    const b = el.getBoundingClientRect()
    // 两个矩形的重叠面积：大于 0 才算“放得上去”
    const w = Math.min(a.right, b.right) - Math.max(a.left, b.left)
    const h = Math.min(a.bottom, b.bottom) - Math.max(a.top, b.top)
    if (w <= 0 || h <= 0) return
    const area = w * h
    if (area > bestArea) {
      bestArea = area
      bestId = Number(id.slice(1))
    }
  })
  dropTargetId.value = bestArea > 0 ? bestId : null
}

/** 松手：若悬停在另一个目标上，把它挂成对方的子目标。 */
async function onNodeDragStop(p: { node: Node }): Promise<void> {
  const target = dropTargetId.value
  dropTargetId.value = null
  const src = String(p.node.id)
  if (target === null || src[0] !== 'g') return
  const child = Number(src.slice(1))
  error.value = ''
  try {
    await setGoalParent(child, target)
    await load()
  } catch (e) {
    error.value = (e as Error).message
    await load() // 失败时复原节点位置
  }
}

/** VueFlow 自己删边（Backspace）后，同步到后端。 */
async function onEdgesChange(changes: EdgeChange[]): Promise<void> {
  if (!changes.some((c) => c.type === 'remove')) return
  for (const c of changes) {
    if (c.type !== 'remove' || !('id' in c)) continue
    const edge = edges.value.find((e) => e.id === c.id)
    if (!edge) continue
    const s = String(edge.source)
    const t = String(edge.target)
    if (s[0] === 'g' && t[0] === 'g') {
      // 仅目标间依赖边可删；方向/行动的挂靠边删了也没意义
      error.value = ''
      try {
        await removeGoalDep(Number(t.slice(1)), Number(s.slice(1)))
      } catch (e) {
        error.value = (e as Error).message
      }
    }
  }
  await load()
}

/** VueFlow 自己删节点（Backspace）→ 弹确认框，确认后才真删后端。 */
async function onNodesChange(changes: NodeChange[]): Promise<void> {
  // 拖动/选中也会触发 nodes-change，只关心 remove；没有 remove 就啥也不做，
  // 否则每次拖动都会重拉数据重建图，布局跟着乱跳。
  if (!changes.some((c) => c.type === 'remove')) return

  for (const c of changes) {
    if (c.type !== 'remove' || !('id' in c)) continue
    const node = nodes.value.find((n) => n.id === c.id)
    if (!node) continue
    const num = Number(String(c.id).slice(1))
    const kind = String(c.id)[0]
    // 非目标节点（方向/行动）不在这里删，交给各自的弹窗
    if (kind !== 'g') continue
    const title = (node.data as { title?: string } | undefined)?.title ?? `#${num}`
    if (!window.confirm(`删除目标「${title}」？相关依赖边一并删除。`)) {
      await load() // 取消 → 重建图，复原被 VueFlow 移除的节点
      return
    }
    error.value = ''
    try {
      await deleteGoal(num)
    } catch (e) {
      error.value = (e as Error).message
    }
  }
  await load()
}

/** 点目标节点上的铅笔 → 开编辑弹窗。 */
function onGoalEdit(goalId: number): void {
  const goal = graph.value?.goals.find((g) => g.id === goalId)
  goalModal.value?.open(goal)
}

/**
 * 拖手柄连线：A(source) → B(target) ⇔ B 依赖 A，即 addGoalDep(B, A)。
 * 只允许目标节点之间连（方向/行动节点的连线是自动生成的，禁止手动连）。
 */
async function onConnect(params: { source: string; target: string }): Promise<void> {
  error.value = ''
  const { source, target } = params
  if (source === target) return
  const sk = source[0]
  const tk = target[0]
  const sid = Number(source.slice(1))
  const tid = Number(target.slice(1))
  try {
    if (sk === 'g' && tk === 'g') {
      // 目标间：target 依赖 source
      await addGoalDep(tid, sid)
    } else {
      return
    }
    await load()
  } catch (e) {
    error.value = (e as Error).message
  }
}

/** 小地图节点配色：目标和行动用不同色，便于分辨。 */
function miniColor(n: Node): string {
  return String(n.id).charAt(0) === 'a' ? 'var(--ds-text-soft)' : 'var(--ds-primary)'
}

/** 搜索面板：`/` 打开，选中后在图里选中并居中。 */
const searchOpen = ref(false)
// 面板开着就独占弹窗作用域：背后的 g/e/f/j/k 等全部失效，Esc 关面板
useModal(searchOpen, { id: 'goalSearch.escape', desc: '关闭目标搜索' })

/** 跳到一个目标：选中它 + 居中显示。 */
async function jumpToGoal(id: number): Promise<void> {
  selectedGoalId.value = id
  await nextTick()
  fitView({ nodes: [`g${id}`], padding: 0.8, duration: 300 })
}

/** 搜索面板的候选：全部目标（不受当前层/折叠影响，跨层可搜）。 */
const searchItems = computed<PaletteItem[]>(() =>
  (graph.value?.goals ?? []).map((g) => ({ id: `g${g.id}`, label: g.title, sub: g.status })),
)

/** 面板里选中一项 → 在图里选中并居中。 */
function onSearchPick(item: PaletteItem): void {
  void jumpToGoal(Number(item.id.slice(1)))
}

/** 按方向找最近的其它目标节点，选中它。j/k 比 y 轴，h/l 比 x 轴。 */
function moveSelection(dir: 'down' | 'up' | 'left' | 'right'): void {
  const cur = selectedGoalId.value
  if (cur === null) return
  const self = nodes.value.find((n) => n.id === `g${cur}`)
  if (!self) return
  let best: GraphNode | null = null
  let bestGap = Infinity
  for (const n of nodes.value) {
    if (n.id === self.id || String(n.id)[0] !== 'g') continue
    const dx = n.position.x - self.position.x
    const dy = n.position.y - self.position.y
    const ok =
      dir === 'right' ? dx > 0 && Math.abs(dy) < Math.abs(dx)
      : dir === 'left' ? dx < 0 && Math.abs(dy) < Math.abs(dx)
      : dir === 'down' ? dy > 0 && Math.abs(dx) < Math.abs(dy)
      : dy < 0 && Math.abs(dx) < Math.abs(dy)
    if (!ok) continue
    const gap = Math.hypot(dx, dy)
    if (gap < bestGap) [best, bestGap] = [n, gap]
  }
  if (best) selectedGoalId.value = Number(String(best.id).slice(1))
}

/** 打开弹窗。新建目标默认挂到当前层下。 */
function openGoalModal(goal?: ExpGoal): void {
  goalModal.value?.open(goal, currentParentId.value)
}

/** 可执行列表的实例号（改完目标要让它也重拉）。 */
const readyList = ref<InstanceType<typeof GoalReadyList> | null>(null)

/** 弹窗保存 / 改状态后：重拉当前层；在「可执行」视图下连就绪清单一起刷新。 */
async function onGoalSaved(): Promise<void> {
  await load()
  if (viewMode.value === 'ready') void readyList.value?.reload()
}

onMounted(load)
/** 快捷键：g 新目标、a 新行动（弹窗带上当前选中的目标）。 */
const { register: registerCommands } = useCommands()
registerCommands(
  { id: 'exp.newGoal', keys: ['g'], scope: 'chat', desc: '新建目标', run: () => openGoalModal() },
  { id: 'exp.reload', keys: ['r'], scope: 'chat', desc: '重载目标图', run: () => void load() },
  {
    id: 'exp.fit',
    keys: ['0'],
    scope: 'chat',
    desc: '适应视图',
    run: () => fitView({ padding: 0.1, duration: 300 }),
  },
  {
    id: 'exp.detail',
    keys: ['i'],
    scope: 'chat',
    desc: '打开选中目标详情',
    when: () => selectedGoalId.value !== null,
    run: () => {
      const id = selectedGoalId.value
      if (id === null) return
      const g = graph.value?.goals.find((x) => x.id === id)
      if (g) openGoalModal(g)
    },
  },
  {
    id: 'exp.enterSub',
    keys: ['Enter'],
    scope: 'chat',
    desc: '进入选中目标的子层',
    when: () => {
      const id = selectedGoalId.value
      return id !== null && (graph.value?.goals.find((x) => x.id === id)?.child_count ?? 0) > 0
    },
    run: () => {
      const id = selectedGoalId.value
      if (id !== null) void enterSubgraph(id)
    },
  },
  {
    id: 'exp.moveNext',
    keys: ['j'],
    scope: 'chat',
    desc: '选中下一个目标',
    when: () => selectedGoalId.value !== null,
    run: () => moveSelection('down'),
  },
  {
    id: 'exp.movePrev',
    keys: ['k'],
    scope: 'chat',
    desc: '选中上一个目标',
    when: () => selectedGoalId.value !== null,
    run: () => moveSelection('up'),
  },
  {
    id: 'exp.moveLeft',
    keys: ['h'],
    scope: 'chat',
    desc: '选中左侧目标',
    when: () => selectedGoalId.value !== null,
    run: () => moveSelection('left'),
  },
  {
    id: 'exp.moveRight',
    keys: ['l'],
    scope: 'chat',
    desc: '选中右侧目标',
    when: () => selectedGoalId.value !== null,
    run: () => moveSelection('right'),
  },
  {
    id: 'exp.search',
    keys: ['/'],
    scope: 'chat',
    desc: '搜索目标',
    run: () => {
      searchOpen.value = true
    },
  },
  {
    id: 'exp.relayout',
    keys: ['a'],
    scope: 'chat',
    desc: '重新自动布局',
    run: () => void relayout(),
  },
  {
    id: 'exp.hideDone',
    keys: ['d'],
    scope: 'chat',
    desc: '隐藏/显示已完成目标',
    run: () => {
      hideDoneGoals.value = !hideDoneGoals.value
      void relayout()
    },
  },
  {
    id: 'exp.toggleView',
    keys: ['v'],
    scope: 'chat',
    desc: '切换 图/列表/可执行 视图',
    run: () => cycleViewMode(),
  },
  {
    id: 'exp.toggleCollapse',
    keys: ['e'],
    scope: 'chat',
    desc: '折叠/展开选中目标',
    when: () => selectedGoalId.value !== null,
    run: () => {
      if (selectedGoalId.value !== null) void toggleCollapse(selectedGoalId.value)
    },
  },
  {
    id: 'exp.focus',
    keys: ['f'],
    scope: 'chat',
    desc: '专注选中目标及其依赖',
    when: () => selectedGoalId.value !== null || focusGoalId.value !== null,
    run: () => {
      void setFocus(selectedGoalId.value)
    },
  },
  {
    id: 'exp.deselect',
    keys: ['Escape'],
    scope: 'chat',
    desc: '取消选中目标 / 返回上一层',
    when: () => selectedGoalId.value !== null || focusGoalId.value !== null || currentParentId.value !== null,
    run: () => {
      // 有选中/专注先清掉，否则退回上一层
      if (selectedGoalId.value !== null || focusGoalId.value !== null) {
        selectedGoalId.value = null
        if (focusGoalId.value !== null) void setFocus(null)
        return
      }
      void goUp()
    },
  },
)
</script>

<template>
  <div class="graph-head">
    <h1>目标图</h1>
    <nav v-if="currentParentId !== null" class="crumbs">
      <a href="#" @click.prevent="goToLayer(null)">全部</a>
      <template v-for="(g, i) in visibleCrumbs" :key="g.id">
        <span class="sep">/</span>
        <a
          v-if="i < visibleCrumbs.length - 1"
          href="#"
          @click.prevent="clickCrumb(g)"
        >{{ g.title }}</a>
        <span v-else class="crumb-current">{{ g.title }}</span>
      </template>
      <a href="#" class="up" @click.prevent="goUp">↩ 上一层</a>
    </nav>
  </div>

  <div v-if="error" class="alert alert-error">{{ error }}</div>
  <div v-if="!ready && !error" class="empty">加载中…</div>
  <div v-if="ready && !error && viewMode !== 'ready' && nodes.length === 0" class="empty layer-hint">
    这一层还没有目标 —— 点下方「＋ 新目标」建一个（会自动挂到当前层）。
  </div>

  <div v-if="ready" class="graph-wrap">
    <div class="graph-tools">
      <button class="btn btn-ghost search-btn" @click="searchOpen = true">
        <Icon name="search" :size="13" /> 搜索目标 <kbd>/</kbd>
      </button>
      <label class="toggle"><el-checkbox v-model="hideDoneGoals" @change="relayout" /> 隐藏已完成目标 <kbd>d</kbd></label>
      <button class="btn btn-ghost" @click="relayout"><Icon name="magic" :size="13" /> 自动布局 <kbd>a</kbd></button>
      <div class="view-switch">
        <button
          v-for="m in VIEW_MODES"
          :key="m"
          class="btn btn-sm"
          :class="viewMode === m ? 'btn-primary' : 'btn-ghost'"
          @click="setViewMode(m)"
        >{{ VIEW_LABEL[m] }}</button>
      </div>
      <template v-if="selectedDep">
        <button class="btn btn-primary" @click="depToParent">↳ 改为子目标</button>
        <button class="btn btn-ghost" @click="selectedDep = null">取消</button>
      </template>
      <template v-else-if="selectedGoalId !== null">
        <button class="btn btn-primary" @click="promoteSibling"><Icon name="up" :size="13" /> 提到同级并反转依赖</button>
      </template>
      <button class="btn btn-primary" @click="openGoalModal()">＋ 新目标</button>
    </div>
    <div v-if="viewMode === 'graph'" class="graph-canvas">
      <VueFlow
        v-model:nodes="nodes"
        v-model:edges="edges"
        fit-view-on-init
        @node-click="onNodeClick"
        @nodes-change="onNodesChange"
        @edges-change="onEdgesChange"
        @connect="onConnect"
        @edge-click="onEdgeClick"
        @node-drag="onNodeDrag"
        @node-drag-stop="onNodeDragStop"
      >
        <template #node-goal="props">
          <GoalNode
            v-bind="props"
            :selected="selectedGoalId === Number(String(props.id).slice(1))"
            :drop-target="dropTargetId === Number(String(props.id).slice(1))"
            @edit="onGoalEdit(Number(String(props.id).slice(1)))"
            @enter="enterSubgraph(Number(String(props.id).slice(1)))"
            @toggle-collapse="toggleCollapse(Number(String(props.id).slice(1)))"
          />
        </template>
        <MiniMap pannable zoomable :node-color="miniColor" />
      </VueFlow>
    </div>
    <GoalListView
      v-else-if="viewMode === 'list'"
      :goals="graph?.goals ?? []"
      @pick="openGoalModal"
    />
    <GoalReadyList v-else ref="readyList" @pick="openGoalModal" />
  </div>

  <GoalModal ref="goalModal" @saved="onGoalSaved" />

  <CommandPalette
    v-model:visible="searchOpen"
    title="搜索目标"
    placeholder="输入目标标题…"
    :items="searchItems"
    :current-id="selectedGoalId === null ? null : `g${selectedGoalId}`"
    @select="onSearchPick"
  />
</template>

<style scoped>
.graph-head {
  display: flex;
  justify-content: space-between;
  align-items: center;
  flex-wrap: wrap;
  gap: 8px;
}
/* 工具条里的按键提示：小号、低对比，不抢按钮文字 */
.graph-tools kbd {
  margin-left: 4px;
  padding: 0 4px;
  border: 1px solid var(--ds-border, #d0d7e2);
  border-radius: 4px;
  font-size: 10px;
  line-height: 15px;
  color: var(--ds-text-soft);
  background: var(--ds-bg-soft, #f4f6fa);
}
.search-btn {
  display: inline-flex;
  align-items: center;
  gap: 4px;
}
/* 面包屑：从「全部」到当前层的路径，可点回任意祖先 */
.crumbs {
  display: flex;
  align-items: center;
  gap: 6px;
  flex-wrap: wrap;
  font-size: 13px;
  color: var(--ds-text-soft);
}
.crumbs a {
  color: var(--ds-primary, #4f8cff);
  text-decoration: none;
}
.crumbs a:hover {
  text-decoration: underline;
}
.crumb-current {
  font-weight: 600;
  color: var(--ds-text);
}
.crumbs .up {
  margin-left: 8px;
  color: var(--ds-text-soft);
}
.layer-hint {
  position: absolute;
  top: 40%;
  left: 50%;
  transform: translateX(-50%);
  z-index: 5;
  pointer-events: none;
}
.toggle {
  font-size: 14px;
  display: flex;
  align-items: center;
  gap: 4px;
}
.toggle.off {
  opacity: 0.4;
  cursor: not-allowed;
}
/* 视图切换：图 / 列表 / 可执行 三段 */
.view-switch {
  display: inline-flex;
  gap: 2px;
}
.sel-tip {
  font-size: 12px;
  color: var(--ds-text-soft);
}
.graph-wrap {
  position: relative;
}
/* 操作栏：移到画布底部居中（换行时仍从底往上堆） */
.graph-tools {
  position: absolute;
  left: 50%;
  bottom: 12px;
  transform: translateX(-50%);
  z-index: 10;
  display: flex;
  gap: 12px;
  align-items: center;
  flex-wrap: wrap;
  justify-content: center;
  max-width: calc(100% - 24px);
  padding: 8px 14px;
  border: 1px solid var(--ds-border);
  border-radius: var(--ds-r-lg);
  background: color-mix(in srgb, var(--ds-surface) 92%, transparent);
  backdrop-filter: blur(6px);
  box-shadow: 0 2px 12px rgb(0 0 0 / 12%);
}
/* 目标图页铺满全屏宽：抵消 .main 的 960px 限宽与左右内边距 */
:global(.main:has(.graph-wrap)) {
  max-width: none;
  padding: 1rem;
}
.graph-canvas {
  width: 100%;
  height: calc(100vh - 76px);
  min-height: 420px;
  border: 1px solid var(--ds-border);
  border-radius: var(--ds-r-md);
  background: color-mix(in srgb, var(--ds-surface) 70%, transparent);
}
/* 列表模式占同画布一样高，内容多时内部滚动 —— 否则底部操作栏会顶上来 */
.goal-list-wrap {
  height: calc(100vh - 76px);
  min-height: 420px;
  overflow-y: auto;
}
</style>
