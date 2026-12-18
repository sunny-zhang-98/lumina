<script setup lang="ts">
/**
 * SOP 流程编辑器 —— vue-flow 画布 + 左侧节点面板。
 *
 * 数据流（和旧的「改一处发一次」不同）：
 * - 打开时 `getSop(name)` 拿原始 `SopSpec`，整份放进 `useSopDraft` 的草稿。
 * - **所有改动只改草稿**，一次请求都不发。
 * - 点「保存」才 `PUT /api/sops/{name}`，整份提交。
 * - **节点坐标存在 `sop.yaml` 里**，属于草稿的一部分：拖动结束 / 点「自动布局」
 *   只写草稿并置脏，仍然是点「保存」才落盘。文件里没写坐标的老文件按网格
 *   兜底摆放（不回写，直到用户真的动了它）。
 *
 * 为什么要这样：后端只剩 `PUT /api/sops/{name}`（要完整 spec），
 * 节点/连线的细粒度接口随角色体系一起删了。
 */
import { computed, onMounted, ref, shallowRef } from 'vue'
import { VueFlow, useVueFlow, type Edge, type EdgeChange, type Node, type NodeChange } from '@vue-flow/core'
import { MiniMap } from '@vue-flow/minimap'
import '@vue-flow/minimap/dist/style.css'
import '@vue-flow/core/dist/style.css'
import '@vue-flow/core/dist/theme-default.css'
import { layoutLR } from '@/composables/useGoalLayout'
import { ElMessage } from 'element-plus'
import { ElDialog } from 'element-plus'
import 'element-plus/es/components/dialog/style/css'
import FlowUserNode from '@/components/flow/FlowUserNode.vue'
import FlowSwitchModeNode from '@/components/flow/FlowSwitchModeNode.vue'
import FlowSceneNode from '@/components/flow/FlowSceneNode.vue'
import FlowCommandNode from '@/components/flow/FlowCommandNode.vue'
import FlowPruneNode from '@/components/flow/FlowPruneNode.vue'
import FlowToolNode from '@/components/flow/FlowToolNode.vue'
import ToolSchemaHint from '@/components/flow/ToolSchemaHint.vue'
import CodeEditor from '@/components/CodeEditor.vue'
import WorkModeEditorDialog from '@/components/WorkModeEditorDialog.vue'
import { useSopDraft } from '@/composables/useSopDraft'
import type { StepNode, StepType } from '@/api/flow'

const props = defineProps<{
  /** 要编辑哪份 SOP。名字就是身份（目录名 = spec.name）。 */
  sopName: string
  currentStepId?: string | null
  /** 会话实时开关：send_command 表单里未填的项用它兜底。 */
  sessionDefaults?: {
    thinking: boolean
    model_id: string | null
    trust_level: number | null
  }
  providers?: import('@/api/chat').Provider[]
  /** 全量工具定义 —— 模式 / 策略编辑器要用它列出工具。 */
  allTools?: import('@/api/chat').ToolDef[]
}>()
const emit = defineEmits<{ close: []; changed: [] }>()

const draftApi = useSopDraft()
const { draft, dirty, loading, saving, error, loadErrors, nodeMap, externalChange, resolveExternalChange } =
  draftApi

const FLOW_ID = 'flow-editor'
const { fitView, screenToFlowCoordinate, nodes: flowNodes, onNodesInitialized } = useVueFlow(FLOW_ID)

/**
 * 首次「节点已初始化」时适配一次视图。
 *
 * 必须在 `onNodesInitialized` 里做，不能靠 `onMounted` + `setTimeout`：
 * 首次打开时 `useVueFlow()` 在 setup 里调用，拿到的还是刚 create 的 store，
 * 而 `<VueFlow>` 要挂载并量完节点才把数据灌进去 —— 那时再 `fitView` 才是
 * 对着一张有节点的图画，否则适配的是空图（表现就是首次打开卡住 / 白屏 /
 * 视图缩到 0，刷新后才好）。
 */
let didInitialFit = false
onNodesInitialized(() => {
  if (didInitialFit) return
  didInitialFit = true
  void fitView({ padding: 0.2 })
})


// shallowRef：vue-flow 的 Node/Edge 是深泛型，用 ref 会触发 UnwrapRef 深度爆炸
// （TS2589）。这些数据整份替换，不需要深层响应式。
const nodes = shallowRef<Node[]>([])
const edges = shallowRef<Edge[]>([])

/** 编辑中的节点 id；null = 弹窗关闭。 */
const editingId = ref<string | null>(null)
const editing = computed<StepNode | null>(() =>
  editingId.value ? (nodeMap.value.get(editingId.value) ?? null) : null,
)

/** 画布的 edge id 约定：`${source}->${target}`。连线没有自己的 id。 */
const edgeId = (source: string, target: string) => `${source}->${target}`
function parseEdgeId(id: string): { source: string; target: string } | null {
  const i = id.indexOf('->')
  if (i < 0) return null
  return { source: id.slice(0, i), target: id.slice(i + 2) }
}

/** 模式表（草稿里的）。右侧栏和下拉都用它。 */
const modes = computed(() =>
  Object.entries(draft.value?.modes ?? {}).map(([id, m]) => ({ id, name: m.name })),
)

/** 当前 SOP 配了元工具吗 —— 决定「切模式」节点有没有意义。
 *
 * 直接读 `spec.meta_tools`。**不要**去 `tools` 里找 `tool.` 前缀的键：
 * `tools` 是业务工具的放行表（`fs.read_file` 等），元工具从来不在里面，
 * 那样判断恒为 false，警告会一直挂着。
 */
const metaEnabled = computed(() => draft.value?.meta_tools === true)

/** 把草稿渲染到画布。任何改动草稿后调一次。 */
async function render(): Promise<void> {
  const s = draft.value
  if (!s) {
    nodes.value = []
    edges.value = []
    return
  }
  const rawNodes: Node[] = s.nodes.map((n, i) => ({
    id: n.id,
    // 节点类型 → 画布组件。用表查而不是三目链：链条一长就没人看得懂，
    // 加一种类型还得在链条中间找准插的位置。
    type:
      {
        switch_mode: 'flow-mode',
        scene: 'flow-scene',
        send_command: 'flow-command',
        prune: 'flow-prune',
        tool_call: 'flow-tool',
        user_talk: 'flow-user',
      }[n.type] ?? 'flow-user',
    // 坐标以文件为准。文件里没写的（老文件 / 手写的 yaml）按网格兜底摆一下，
    // **不回写** —— 用户没动它，就不该凭空往人家文件里塞坐标。
    position: n.position ?? fallbackPos(i),
    data: {
      type: n.type,
      title: n.title,
      config: n.config,
      isStart: s.entry === n.id,
      isCurrent: props.currentStepId === n.id,
      // 切模式节点要显示模式名。从**草稿**传下去 —— 右侧栏刚改完名字，
      // 画布立刻跟着变；节点自己发请求既拿不到草稿里的改动，接口也早删了。
      modes: modes.value,
    },
  }))
  // `next` 就是目标节点 id 的数组。过滤掉空值：vue-flow 收到 id 为 null 会崩。
  const rawEdges: Edge[] = s.nodes.flatMap(n =>
    n.next
      .filter(Boolean)
      .map(target => ({ id: edgeId(n.id, target), source: n.id, target })),
  )
  nodes.value = rawNodes
  edges.value = rawEdges
}

/** 没有坐标时的兜底摆放：横向排一行，只影响显示，不落盘。 */
function fallbackPos(i: number): { x: number; y: number } {
  return { x: i * 260, y: 0 }
}

/** 网格边长，和画布背景点阵（`background-size`）以及 `snap-grid` 保持一致。 */
const GRID = 18

/**
 * 当前视口中心对应的画布坐标。新建节点就放这儿。
 *
 * 对到网格上：和拖拽吸附同一套坐标，否则新建的节点会歪在格子之外，
 * 一拖动就跳一下。
 */
function viewportCenter(): { x: number; y: number } {
  const el = document.querySelector(`#${FLOW_ID}`) as HTMLElement | null
  if (!el) return { x: 0, y: 0 }
  const r = el.getBoundingClientRect()
  const p = screenToFlowCoordinate({ x: r.left + r.width / 2, y: r.top + r.height / 2 })
  return { x: Math.round(p.x / GRID) * GRID, y: Math.round(p.y / GRID) * GRID }
}

onMounted(async () => {
  const ok = await draftApi.load(props.sopName)
  if (!ok) return
  await render()
  // 视图适配交给上面的 `onNodesInitialized`：这里不能再 `setTimeout -> fitView`，
  // 首帧节点还没注册进 store，适配的是空图，会和 `fit-view-on-init` 抢跑。
})

/** 加节点：落在视口中心，只改草稿，立刻打开编辑弹窗。 */
function addStep(type: StepType): void {
  const id = draftApi.addNode(type, viewportCenter())
  if (!id) return
  void render()
  openEditor(id)
}

/** 拖拽连线 → 写进源节点的 `next`。 */
function onConnect(params: { source: string; target: string }): void {
  if (params.source === params.target) return
  draftApi.addEdge(params.source, params.target)
  void render()
}

/** Backspace 删连线 → 从源节点的 `next` 里摘掉。 */
function onEdgesChange(changes: EdgeChange[]): void {
  const removed = changes.filter(c => c.type === 'remove' && 'id' in c)
  if (!removed.length) return
  for (const c of removed) {
    if (c.type !== 'remove' || !('id' in c)) continue
    const p = parseEdgeId(String(c.id))
    if (p) draftApi.removeEdge(p.source, p.target)
  }
  void render()
}

/** Backspace 删节点 → 同时清掉指向它的连线（`removeNode` 里做了）。 */
function onNodesChange(changes: NodeChange[]): void {
  const removed = changes.filter(c => c.type === 'remove' && 'id' in c)
  if (!removed.length) return
  for (const c of removed) {
    if (c.type !== 'remove' || !('id' in c)) continue
    draftApi.removeNode(String(c.id))
  }
  void render()
}

/** 设为起点。 */
function setStart(id: string): void {
  draftApi.setEntry(id)
  void render()
}

// ── 坐标：走草稿，随整份保存落盘 ────────────────────────────────────────
//
// 坐标是 `SopSpec` 的一部分，和节点、连线一样由「保存」一次性提交。
// 拖动结束只写草稿并置脏 —— 拖一下就得点保存，这是和别的改动一致的规则。

/**
 * 拖动结束 → 把所有节点的最新坐标写进草稿。
 *
 * 不能只记 `e.node`：多选一起拖、框选后整组拖的时候，一次拖拽会移动多个节点，
 * 只写其中一个的话，其余位置只活在画布上 —— 点保存就回退了。
 *
 * 干脆不区分拖了几个：整份坐标写一遍。节点数就几十个，`mutate` 一次深拷贝
 * 的开销远小于"漏记某个节点"的调试成本。
 *
 * 两个事件都接：`node-drag-stop` 是拖单个节点，`selection-drag-stop` 是拖选框本体。
 */
function onNodeDragStop(): void {
  draftApi.setPositions(
    flowNodes.value.map(n => ({ id: String(n.id), x: n.position.x, y: n.position.y })),
  )
}

/** 自动布局：elk 重算全图坐标，写进草稿（仍需点保存才落盘）。 */
async function relayout(): Promise<void> {
  const s = draft.value
  if (!s || !s.nodes.length) return
  const pos = await layoutLR(
    s.nodes.map(n => ({ id: n.id, width: 200, height: 70 })),
    s.nodes.flatMap(n => n.next.filter(Boolean).map(t => ({ source: n.id, target: t }))),
    { layerGap: 120, nodeGap: 70 },
  )
  const posMap = new Map(pos.map(p => [p.id, p]))
  draftApi.setPositions(
    s.nodes.map(n => {
      const p = posMap.get(n.id) ?? { x: 0, y: 0 }
      // 对到网格：和拖拽吸附同一套坐标，不然「自动布局」摆出来的图
      // 一碰到拖动就跳一下。
      return { id: n.id, x: Math.round(p.x / GRID) * GRID, y: Math.round(p.y / GRID) * GRID }
    }),
  )
  // 草稿变了要重画，否则画布上还是旧位置。
  await render()
  void fitView({ padding: 0.2 })
}

/** 所有可选模型（摊平 providers）。 */
const allModels = computed(() =>
  (props.providers ?? []).flatMap(p =>
    p.models.map(m => ({ id: m.id, label: `${p.label} · ${m.label}` })),
  ),
)

/** 会话默认值。 */
const sd = computed(() => props.sessionDefaults)

// ── 调工具节点：工具下拉 + 参数 JSON 文本 ────────────────────────────────
//
// 参数在 `config.params` 里是对象，但编辑时只能是文本 —— 中间态（`{` 这种
// 半个 JSON）必须能存住，不能每敲一个键就解析失败并把它扔掉。所以文本单独
// 放一个 ref，只在解析成功时才写回 `form.config.params`。

const sortedTools = computed(() =>
  [...(props.allTools ?? [])].sort((a, b) => a.name.localeCompare(b.name)),
)
const paramsText = ref('{}')
const paramsError = ref('')

/** 选中的工具定义 —— 参数框旁边的 schema 速查面板用它。 */
const pickedTool = computed(
  () => sortedTools.value.find(t => t.name === String(form.value.config?.tool ?? '')) ?? null,
)

function onParamsInput(raw: string): void {
  paramsText.value = raw
  const t = raw.trim()
  if (!t) {
    // 空 = 无参数。清掉字段而不是写一个空串进去，保存时会按空对象处理。
    paramsError.value = ''
    const c = { ...form.value.config }
    delete c.params
    form.value = { ...form.value, config: c }
    return
  }
  try {
    const v = JSON.parse(t)
    if (typeof v !== 'object' || v === null || Array.isArray(v)) {
      paramsError.value = '参数必须是 JSON 对象，如 { "path": "a.txt" }'
      return
    }
    paramsError.value = ''
    form.value = { ...form.value, config: { ...form.value.config, params: v } }
  } catch {
    paramsError.value = 'JSON 还没写完整（点保存前必须能解析）'
  }
}

// ── 节点编辑弹窗 ────────────────────────────────────────────────────────
//
// 弹窗里改的是本地副本，点「保存」才写回草稿 —— 取消不该留下痕迹。

const form = ref<{ title: string; config: Record<string, unknown> }>({ title: '', config: {} })

function openEditor(id: string): void {
  const n = nodeMap.value.get(id)
  if (!n) return
  editingId.value = id
  form.value = { title: n.title, config: JSON.parse(JSON.stringify(n.config ?? {})) }
  // 调工具节点：把参数对象摊成文本，供编辑框显示。
  paramsText.value = n.config?.params
    ? JSON.stringify(n.config.params, null, 2)
    : '{}'
  paramsError.value = ''
}

function saveStep(): void {
  const id = editingId.value
  if (!id) return
  draftApi.updateNode(id, { title: form.value.title, config: form.value.config })
  editingId.value = null
  void render()
}

// ── 保存 ────────────────────────────────────────────────────────────────

async function onSave(): Promise<void> {
  const r = await draftApi.save()
  if (r.ok) {
    ElMessage.success('已保存')
    emit('changed')
    await render()
    return
  }
  ElMessage.error(r.message)
  if (r.stale) {
    // 磁盘被外部改过：重新读一份，别让用户对着过期内容继续改。
    const ok = await draftApi.load(props.sopName)
    if (ok) await render()
  }
}

// ── 右侧「模式」栏 ──────────────────────────────────────────────────────
//
// 模式本体在草稿里；弹窗只负责编辑其中一个。

/** 模式编辑弹窗打开的 id；null = 关闭。 */
const editingModeId = ref<string | null>(null)
const showModeEditor = ref(false)
/** 模式弹窗实例，保存时从它取改动。 */
const modeEditorRef = ref<{ snapshot: () => {
  name: string
  auto_run: Record<string, boolean>
  policies: Record<string, string[]>
} } | null>(null)

function openModeEditor(id: string | null): void {
  if (!id) {
    ElMessage.warning('请先在下拉里选择一个模式')
    return
  }
  editingModeId.value = id
  showModeEditor.value = true
}

function createMode(): void {
  const id = draftApi.addMode('新模式')
  if (!id) return
  openModeEditor(id)
}

/** 模式弹窗关闭后：把改动合进草稿（弹窗自己不发请求）。 */
function onModeSaved(): void {
  const id = editingModeId.value
  const patch = modeEditorRef.value?.snapshot()
  if (id && patch) draftApi.updateMode(id, patch)
  void render()
}

/** 策略库被弹窗改过（新建 / 删除策略）：写回草稿顶层 `policies`。 */
function onPoliciesUpdated(p: import('@/api/flow').SopSpec['policies']): void {
  draftApi.mutate(d => {
    d.policies = p
  })
}
</script>

<template>
  <div class="flow-editor">
    <header class="bar">
      <span class="flow-owner">
        SOP「{{ draft?.title || props.sopName }}」
        <span class="owner-path">{{ props.sopName }}</span>
      </span>
      <span v-if="dirty" class="dirty" title="有未保存的改动">● 未保存</span>
      <div class="spacer" />
      <button type="button" class="btn add" :disabled="loading" @click="addStep('user_talk')">＋ 用户对话</button>
      <button type="button" class="btn add" :disabled="loading" @click="addStep('switch_mode')">＋ 切模式</button>
      <button type="button" class="btn add" :disabled="loading" @click="addStep('scene')">＋ 场景</button>
      <button type="button" class="btn add" :disabled="loading" @click="addStep('send_command')">＋ 发指令</button>
      <button type="button" class="btn add" :disabled="loading" @click="addStep('prune')">＋ 清理</button>
      <button type="button" class="btn add" :disabled="loading" @click="addStep('tool_call')">＋ 调工具</button>
      <span class="sep" />
      <button type="button" class="btn" @click="fitView({ padding: 0.2 })">适配视图</button>
      <button
        type="button"
        class="btn"
        :disabled="loading || !draft?.nodes.length"
        title="按连线方向重排全图坐标（改完记得保存）"
        @click="relayout"
      >自动布局</button>
      <button
        type="button"
        class="btn primary"
        :disabled="!dirty || saving || loading"
        @click="onSave"
      >{{ saving ? '保存中…' : '保存' }}</button>
    </header>

    <p v-if="error" class="err">{{ error }}</p>
    <ul v-if="loadErrors.length > 1" class="err-list">
      <li v-for="(e, i) in loadErrors" :key="i">{{ e }}</li>
    </ul>

    <!--
      磁盘被外面改了，而这边还有没保存的改动。
      **必须让用户自己选** —— 两边都是他的东西，自动选哪边都是丢数据。
    -->
    <div v-if="externalChange" class="ext-banner">
      <span class="ext-text">
        <template v-if="externalChange.deleted">
          <b>{{ externalChange.name }}</b> 的文件已被外部删除。
        </template>
        <template v-else-if="!externalChange.ok">
          <b>{{ externalChange.name }}</b> 的文件被外部改坏了（{{ externalChange.errors.join('；') }}），
          当前显示的是内存里的旧版本。
        </template>
        <template v-else>
          <b>{{ externalChange.name }}</b> 的文件被外部修改过，而你这边还有未保存的改动。
        </template>
      </span>
      <span class="ext-actions">
        <button type="button" class="btn primary" @click="resolveExternalChange('keep-mine')">
          保留我的
        </button>
        <button type="button" class="btn" @click="resolveExternalChange('reload')">
          加载新的
        </button>
        <button type="button" class="btn" @click="resolveExternalChange('later')">
          稍后再说
        </button>
      </span>
    </div>

    <div class="canvas-row">
      <div class="stage">
        <VueFlow
          :id="FLOW_ID"
          v-model:nodes="nodes"
          v-model:edges="edges"
          class="canvas"
          :min-zoom="0.2"
          :max-zoom="1.6"
          :default-viewport="{ zoom: 0.9 }"
          :snap-to-grid="true"
          :snap-grid="[18, 18]"
          @connect="onConnect"
          @node-drag-stop="onNodeDragStop"
          @selection-drag-stop="onNodeDragStop"
          @edges-change="onEdgesChange"
          @nodes-change="onNodesChange"
        >
          <template #node-flow-user="slotProps">
            <FlowUserNode
              v-bind="slotProps"
              @edit="openEditor(slotProps.id)"
              @set-start="setStart(slotProps.id)"
            />
          </template>
          <template #node-flow-mode="slotProps">
            <FlowSwitchModeNode v-bind="slotProps" @edit="openEditor(slotProps.id)" />
          </template>
          <template #node-flow-scene="slotProps">
            <FlowSceneNode v-bind="slotProps" @edit="openEditor(slotProps.id)" />
          </template>
          <template #node-flow-command="slotProps">
            <FlowCommandNode v-bind="slotProps" @edit="openEditor(slotProps.id)" />
          </template>
          <template #node-flow-prune="slotProps">
            <FlowPruneNode v-bind="slotProps" @edit="openEditor(slotProps.id)" />
          </template>
          <template #node-flow-tool="slotProps">
            <FlowToolNode v-bind="slotProps" @edit="openEditor(slotProps.id)" />
          </template>
          <MiniMap />
        </VueFlow>

        <div v-if="!loading && draft && draft.nodes.length === 0" class="empty">
          <p class="empty-title">还没有节点</p>
          <p class="empty-tip">用上方「＋ 用户对话 / 切模式 / 场景 / 发指令」添加，拖节点右侧圆点到另一个节点即可连线。</p>
          <p class="empty-tip">user_talk 节点上可以「设为起点」，它决定了流程从哪儿开始。</p>
        </div>
      </div>

      <!-- 右侧「模式」栏：模式本体的增改入口。图里的「切模式」节点只负责选。 -->
      <aside class="modes">
        <header class="modes-head">
          <span class="modes-title">模式</span>
          <button type="button" class="btn mini" :disabled="loading" @click="createMode">＋ 新建</button>
        </header>
        <p class="modes-tip">决定「元工具间接调用」放行哪些工具。</p>
        <ul class="mode-list">
          <li v-for="m in modes" :key="m.id" class="mode-item">
            <span class="mode-name" :title="m.id">{{ m.name }}</span>
            <button type="button" class="mode-edit" title="编辑此模式" @click="openModeEditor(m.id)"><Icon name="edit" :size="12" /></button>
          </li>
          <li v-if="modes.length === 0" class="modes-hint">还没有模式。</li>
        </ul>
      </aside>
    </div>

    <!-- 节点编辑弹窗：三种类型各一套表单，靠 editing.type 切换 -->
    <!-- `v-if` 不只是控制显示：它同时让模板里的 `editing` 收窄成非 null -->
    <ElDialog
      v-if="editing && editingId"
      model-value
      :title="editing.type === 'user_talk' ? '用户对话' : editing.type === 'switch_mode' ? '切模式' : '节点'"
      width="640px"
      top="8vh"
      append-to-body
      @update:model-value="v => { if (!v) editingId = null }"
    >
      <div class="modal">
        <h3>{{ editing.type === 'user_talk' ? '用户对话' : editing.type === 'switch_mode' ? '切模式' : editing.type === 'scene' ? '场景分隔' : editing.type === 'prune' ? '清理过程消息' : editing.type === 'tool_call' ? '调用工具' : '发指令' }}</h3>
        <label>标题
          <input v-model="form.title" />
        </label>

        <!-- 场景节点没有 config：分段是固定的，标题就是分隔线上显示的名字。 -->
        <label v-if="editing.type === 'scene'">这一段的标题
          <p class="modes-hint">
            流程走到这里时，消息列表里会插一条分隔线，上面写的就是标题。
            它同时是「清理」节点的分段边界 —— 一段 = 最后一条分隔线之后的全部消息。
          </p>
          <p v-if="!form.title.trim()" class="modes-hint" style="color: var(--ds-danger)">
            标题为空会退回显示节点 id 前 8 位，建议填一个看得懂的名字。
          </p>
        </label>

        <label v-if="editing.type === 'switch_mode'">工作模式
          <div class="mode-pick">
            <select
              :value="String(form.config.mode_id ?? '')"
              @change="form.config = { ...form.config, mode_id: ($event.target as HTMLSelectElement).value || undefined }"
            >
              <option value="">选择工作模式</option>
              <option v-for="m in modes" :key="m.id" :value="m.id">{{ m.name }}</option>
            </select>
            <button
              type="button"
              class="btn"
              title="编辑选中的模式"
              @click="openModeEditor(String(form.config.mode_id ?? ''))"
            ><Icon name="edit" :size="12" /> 编辑</button>
          </div>
          <div v-if="!metaEnabled" class="modes-hint">
            <Icon name="warnFilled" :size="12" /> 这份 SOP 没开「元工具」，模型看不见 tool.invoke —— 这个节点切了也不会有任何效果。
          </div>
        </label>

        <label v-if="editing.type === 'prune'">清理范围
          <p class="modes-hint">
            把「最近一条场景记录之后」的消息里、没有打过标记的，全部标成删除。
            打了「保留」的不动，所以摘要节点产出的那条会活下来。
          </p>
        </label>

        <!--
          工具调用节点：工具名 + 固定参数（JSON）。
          参数是写死的，不做模板渲染 —— 这个节点跑什么，由流程作者决定，
          不由上游输出或模型决定。所以也不问审批：没有模型参与的那一下，
          没有「拦住乱来」的需求。
        -->
        <template v-if="editing.type === 'tool_call'">
          <label>工具
            <select
              :value="String(form.config.tool ?? '')"
              @change="form.config = { ...form.config, tool: ($event.target as HTMLSelectElement).value || undefined }"
            >
              <option value="">选择工具</option>
              <option v-for="t in sortedTools" :key="t.name" :value="t.name">
                {{ t.name }} — {{ t.chinese_name }}
              </option>
            </select>
          </label>
          <!-- 左看 schema 参考、右写参数：参数是要动手写的地方，放在右边更顺手 -->
          <div class="tool-call-row">
            <ToolSchemaHint class="tool-call-schema" :tool="pickedTool" />
            <div class="tool-call-params">
              <span class="tool-call-label">参数（JSON 对象）</span>
              <CodeEditor
                :model-value="paramsText"
                lang="json"
                :max-height="360"
                :min-height="260"
                @update:model-value="onParamsInput"
              />
            </div>
          </div>
          <p v-if="paramsError" class="modes-hint" style="color: #ef4444">{{ paramsError }}</p>
          <p v-else class="modes-hint">
            参数写死在节点里，不做模板渲染。节点执行不过工作模式、不问审批，结果落一条消息后继续往下走。
          </p>
        </template>

        <template v-if="editing.type === 'send_command'">
          <label>指令内容
            <textarea
              rows="4"
              :value="String(form.config.content ?? '')"
              @input="form.config = { ...form.config, content: ($event.target as HTMLTextAreaElement).value }"
            />
          </label>
          <label class="chk">
            <input
              type="checkbox"
              :checked="form.config.attach_input === true"
              @change="form.config = { ...form.config, attach_input: ($event.target as HTMLInputElement).checked || undefined }"
            />
            <span>执行前先要用户填一句话（拼在指令内容前面）</span>
          </label>
          <label v-if="form.config.attach_input === true">输入框提示语
            <input
              type="text"
              :value="String(form.config.input_hint ?? '')"
              placeholder="这次要做什么"
              @input="form.config = { ...form.config, input_hint: ($event.target as HTMLInputElement).value || undefined }"
            />
          </label>
          <label>最多跑几轮
            <input
              type="number"
              :value="form.config.max_loops ?? ''"
              @input="form.config = { ...form.config, max_loops: Number(($event.target as HTMLInputElement).value) || undefined }"
            />
          </label>
          <label class="chk">
            <input
              type="checkbox"
              :checked="form.config.keep_turn === true"
              @change="form.config = { ...form.config, keep_turn: ($event.target as HTMLInputElement).checked || undefined }"
            />
            <span>本轮消息默认保留（不被清理节点删掉）</span>
          </label>
          <!-- 下面几项留空 = 跑的时候按会话当时的实时状态补。 -->
          <label class="chk">
            <input
              type="checkbox"
              :checked="form.config.thinking === true"
              @change="form.config = { ...form.config, thinking: ($event.target as HTMLInputElement).checked }"
            />
            <span>开启思考（默认跟随会话：{{ sd?.thinking ? '开' : '关' }}）</span>
          </label>
          <label>信任度档位
            <select
              :value="form.config.trust_level ?? ''"
              @change="form.config = { ...form.config, trust_level: ($event.target as HTMLSelectElement).value === '' ? undefined : Number(($event.target as HTMLSelectElement).value) }"
            >
              <option value="">跟随会话（{{ sd?.trust_level ?? '默认' }} 档）</option>
              <option v-for="l in [1,2,3,4,5]" :key="l" :value="l">{{ l }} 档</option>
            </select>
          </label>
          <label>模型
            <select
              :value="String(form.config.model_id ?? '')"
              @change="form.config = { ...form.config, model_id: ($event.target as HTMLSelectElement).value || undefined }"
            >
              <option value="">跟随会话（{{ sd?.model_id ?? '默认' }}）</option>
              <option v-for="m in allModels" :key="m.id" :value="m.id">{{ m.label }}</option>
            </select>
          </label>
        </template>

        <footer>
          <button type="button" class="btn" @click="editingId = null">取消</button>
          <button type="button" class="btn primary" @click="saveStep">保存</button>
        </footer>
      </div>
    </ElDialog>

    <WorkModeEditorDialog
      v-if="editingModeId"
      ref="modeEditorRef"
      v-model="showModeEditor"
      :mode-id="editingModeId"
      :mode="draft?.modes[editingModeId] ?? null"
      :all-tools="allTools ?? []"
      :policies="draft?.policies ?? {}"
      @saved="onModeSaved"
      @update:policies="onPoliciesUpdated"
    />
  </div>
</template>

<style scoped>
/* 调工具节点：schema 速查与参数框并排。
   左 2 右 3 —— schema 只是瞟一眼的参考，参数才是要动手写的地方。 */
.tool-call-row {
  display: grid;
  grid-template-columns: minmax(0, 2fr) minmax(0, 3fr);
  gap: 12px;
  align-items: stretch;
}
.tool-call-schema {
  /* 和左边的编辑器等高，随参数框一起长 —— 否则右边矮一截，看着像没加载完 */
  max-height: none;
  height: 100%;
}
.tool-call-label {
  display: block;
  margin-bottom: 4px;
  color: var(--ds-text-dim);
  font-size: 12px;
}

.flow-editor {
  display: flex;
  flex-direction: column;
  width: 100%;
  height: 100%;
  min-height: 0;
  position: relative;
}
.bar {
  position: relative;
  display: flex;
  align-items: center;
  gap: 8px;
  padding: 8px 12px;
  border-bottom: 1px solid var(--ds-border);
}
.flow-owner {
  font-size: 0.85rem;
  color: var(--ds-text);
  font-weight: 600;
}
.owner-path {
  margin-left: 6px;
  font-family: var(--ds-font-mono);
  font-size: 0.72rem;
  font-weight: normal;
  color: var(--ds-text-dim);
}
.dirty {
  font-size: 0.72rem;
  color: var(--ds-warning);
  flex-shrink: 0;
}

/* 画布 + 右侧模式栏 */
.canvas-row {
  flex: 1;
  min-height: 0;
  display: flex;
}
.modes {
  width: 200px;
  flex-shrink: 0;
  display: flex;
  flex-direction: column;
  border-left: 1px solid var(--ds-border);
  background: var(--ds-surface-2);
  overflow: hidden;
}
.modes-head {
  display: flex;
  align-items: center;
  gap: 8px;
  padding: 10px 12px;
  border-bottom: 1px solid var(--ds-border);
}
.modes-title {
  flex: 1;
  font-size: 0.8rem;
  color: var(--ds-text-soft);
  text-transform: uppercase;
  letter-spacing: 0.04em;
}
.btn.mini {
  padding: 3px 8px;
  font-size: 0.75rem;
}
.mode-list {
  list-style: none;
  margin: 0;
  padding: 6px;
  flex: 1;
  min-height: 0;
  overflow-y: auto;
  display: flex;
  flex-direction: column;
  gap: 4px;
}
.mode-item {
  display: flex;
  align-items: center;
  gap: 6px;
  padding: 6px 8px;
  border: 1px solid var(--ds-border);
  border-radius: var(--ds-r-sm);
  background: var(--ds-surface);
}
.mode-name {
  flex: 1;
  min-width: 0;
  font-size: 0.82rem;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.mode-edit {
  border: none;
  background: none;
  cursor: pointer;
  font-size: 0.8rem;
  opacity: 0.6;
}
.mode-edit:hover {
  opacity: 1;
}
.modes-hint {
  font-size: 0.74rem;
  color: var(--ds-text-dim);
  padding: 8px 12px;
  margin: 0;
}
.modes-tip {
  margin: 0;
  padding: 8px 12px;
  font-size: 0.72rem;
  line-height: 1.5;
  color: var(--ds-text-dim);
  border-bottom: 1px solid var(--ds-border);
}
/* 节点弹窗里：下拉 + 编辑按钮同一行 */
.mode-pick {
  display: flex;
  gap: 6px;
  align-items: center;
}
.mode-pick select {
  flex: 1;
  min-width: 0;
}
.mode-pick .btn {
  flex-shrink: 0;
  padding: 6px 10px;
  font-size: 0.8rem;
  white-space: nowrap;
}
.spacer {
  flex: 1;
}
.sep {
  width: 1px;
  height: 18px;
  background: var(--ds-border);
}
.btn.add {
  border-color: color-mix(in srgb, var(--ds-primary, #4f8cff) 40%, var(--ds-border));
  color: var(--ds-primary, #4f8cff);
}
.btn.add:hover {
  background: var(--ds-primary-bg);
}
.stage {
  position: relative;
  flex: 1;
  min-width: 0;
  min-height: 0;
  margin: 10px 12px 12px;
  border: 1px solid var(--ds-border);
  border-radius: var(--ds-r-md);
  overflow: hidden;
  background-image: radial-gradient(var(--ds-border) 1px, transparent 1px);
  background-size: 18px 18px;
}
/* 右侧模式栏紧贴画布：右边距收掉，否则侧栏边框和画布圆角间露出一条死白 */
.canvas-row > .stage {
  margin-right: 8px;
}
.canvas {
  width: 100%;
  height: 100%;
}
.empty {
  position: absolute;
  inset: 0;
  display: flex;
  flex-direction: column;
  align-items: center;
  justify-content: center;
  gap: 4px;
  pointer-events: none;
  text-align: center;
}
.empty-title {
  margin: 0 0 4px;
  font-size: 14px;
  font-weight: 600;
  color: var(--ds-text-soft);
}
.empty-tip {
  margin: 0;
  max-width: 420px;
  font-size: 12px;
  line-height: 1.7;
  color: var(--ds-text-dim);
}
.err {
  margin: 8px 12px;
  font-size: 12px;
  color: #ef4444;
}
.err-list {
  margin: 0 12px 8px;
  padding-left: 28px;
  font-size: 12px;
  line-height: 1.6;
  color: #ef4444;
}
/* 外部改动的裁决条：浮在画布上方，不占布局高度，避免一动就重排画布。 */
.ext-banner {
  display: flex;
  flex-wrap: wrap;
  gap: 8px 12px;
  align-items: center;
  justify-content: space-between;
  margin: 0 12px 8px;
  padding: 8px 12px;
  border: 1px solid #f0a020;
  border-radius: 6px;
  background: rgba(240, 160, 32, 0.1);
  font-size: 12px;
  line-height: 1.6;
  color: var(--ds-text);
}
.ext-actions {
  display: flex;
  gap: 6px;
  flex-shrink: 0;
}
.modal {
  display: flex;
  flex-direction: column;
  padding: 16px 20px;
}
.modal h3 {
  margin: 0 0 12px;
  font-size: 15px;
}
.modal label {
  display: flex;
  flex-direction: column;
  gap: 4px;
  margin-bottom: 10px;
  font-size: 12px;
  color: var(--ds-text-dim);
}
.modal input,
.modal textarea,
.modal select {
  padding: 6px 8px;
  border: 1px solid var(--ds-border);
  border-radius: var(--ds-r-sm);
  background: var(--ds-surface);
  color: inherit;
  font-size: 13px;
  font-family: inherit;
}
/* 复选框那行横过来，和文字对齐 */
.modal label.chk {
  flex-direction: row;
  align-items: center;
  gap: 8px;
  cursor: pointer;
}
.modal label.chk input {
  width: auto;
  padding: 0;
}
.modal footer {
  display: flex;
  justify-content: flex-end;
  gap: 8px;
  margin-top: 12px;
  /* 内容再长，按钮也始终贴在底部可见处 */
  position: sticky;
  bottom: -16px;
  padding: 10px 0 4px;
  background: var(--ds-surface);
}
.btn {
  padding: 5px 12px;
  border: 1px solid var(--ds-border);
  border-radius: var(--ds-r-sm);
  background: transparent;
  color: inherit;
  font-size: 12px;
  cursor: pointer;
}
.btn:disabled {
  opacity: 0.45;
  cursor: not-allowed;
}
.btn.primary {
  border-color: var(--ds-primary, #4f8cff);
  background: var(--ds-primary, #4f8cff);
  color: #fff;
}
.btn.primary:disabled {
  background: transparent;
  color: var(--ds-text-dim);
}
</style>
