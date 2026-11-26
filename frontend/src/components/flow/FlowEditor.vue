<script setup lang="ts">
/**
 * 流程编辑器 —— vue-flow 画布 + 左侧节点面板。
 *
 * 数据流：
 * - 打开时 `getFlow(id)` 拉整张图，喂给 vue-flow；坐标不存库，每次用 elkjs 重算。
 * - 所有改动（加节点/连线/改标题/删）**立即落库**，前端只做乐观更新后再 `load()` 校准。
 * - 「设为 start」只在 user_talk 节点上开放 —— 后端不校验，纯前端约束（文档要求）。
 */
import { computed, inject, onMounted, ref, shallowRef, type Ref } from 'vue'
import { VueFlow, useVueFlow, type Edge, type EdgeChange, type Node, type NodeChange } from '@vue-flow/core'
import { MiniMap } from '@vue-flow/minimap'
import '@vue-flow/minimap/dist/style.css'
import '@vue-flow/core/dist/style.css'
import '@vue-flow/core/dist/theme-default.css'
import { layoutLR } from '@/composables/useGoalLayout'
import { ElMessage } from 'element-plus'
import FlowUserNode from '@/components/flow/FlowUserNode.vue'
import FlowSwitchRoleNode from '@/components/flow/FlowSwitchRoleNode.vue'
import FlowCommandNode from '@/components/flow/FlowCommandNode.vue'
import WorkModeEditorDialog from '@/components/WorkModeEditorDialog.vue'
import * as api from '@/api/flow'
import type { FlowGraph, FlowStep, StepType } from '@/api/flow'
import type { Role } from '@/api/chat'

const props = defineProps<{
  /** 角色即流：这张图属于哪个角色。 */
  roleId: string
  currentStepId?: string | null
  /** 会话实时开关：send_command 表单里未填的项用它兜底。 */
  sessionDefaults?: {
    thinking: boolean
    model_id: string | null
    role_id: string | null
    trust_level: number | null
  }
  providers?: import('@/api/chat').Provider[]
  /** 全量工具定义 —— 模式编辑器要用它列出可放行的工具。 */
  allTools?: import('@/api/chat').ToolDef[]
}>()
const emit = defineEmits<{ close: []; changed: [] }>()

/** 角色表由 ChatView provide（同一份 ref，那边刷新这里自动跟上）。 */
const roles = inject<Ref<Role[]>>('roles', ref([]))

/** 当前角色开了元工具吗？没开的话，切模式节点不会有任何效果，得提示。 */
const metaEnabled = computed(() => roles.value.find(r => r.id === props.roleId)?.meta_tools === true)
/** 工作模式表：switch_mode 节点的候选项。 */
const workModes = ref<{ id: string; name: string }[]>([])

const FLOW_ID = 'flow-editor'
const { fitView, project } = useVueFlow(FLOW_ID)

const graph = ref<FlowGraph | null>(null)
// shallowRef：vue-flow 的 Node/Edge 是深泛型，用 ref 会触发 UnwrapRef 深度爆炸
// （TS2589）。这些数据整份替换，不需要深层响应式。
const nodes = shallowRef<Node[]>([])
const edges = shallowRef<Edge[]>([])
const loading = ref(false)
const error = ref('')
/** 编辑中的节点（弹窗）；null = 弹窗关闭。 */
const editing = ref<FlowStep | null>(null)

/** 节点 id → StepStep，供事件回调查。 */
const stepMap = computed(() => {
  const m = new Map<string, FlowStep>()
  graph.value?.steps.forEach((s) => m.set(s.id, s))
  return m
})

/** 拉整张图 → 布局 → 灌进画布。任何写操作后都调一次。 */
async function load() {
  loading.value = true
  error.value = ''
  try {
    const g = await api.getFlow(props.roleId)
    graph.value = g
    const rawNodes: Node[] = g.steps.map((s) => ({
      id: s.id,
      type:
        s.type === 'switch_mode'
          ? 'flow-role'
          : s.type === 'send_command'
            ? 'flow-command'
            : 'flow-user',
      position: { x: 0, y: 0 },
      data: {
        type: s.type,
        title: s.title,
        config: s.config,
        isStart: g.start_step_id === s.id,
        isCurrent: props.currentStepId === s.id,
      },
    }))
    const rawEdges: Edge[] = g.connects.map((c) => ({
      id: c.id,
      source: c.source_step_id,
      target: c.target_step_id,
      label: c.label ?? undefined,
    }))
    const pos = await layoutLR(
      rawNodes.map((n) => ({ id: n.id, width: 200, height: 70 })),
      rawEdges.map((e) => ({ source: e.source, target: e.target })),
      { layerGap: 120, nodeGap: 70 },
    )
    const posMap = new Map(pos.map((p) => [p.id, p]))
    for (const n of rawNodes) {
      n.position = posMap.get(n.id) ?? { x: 0, y: 0 }
    }
    nodes.value = rawNodes
    edges.value = rawEdges
    // 弹窗里的画布要等 el-dialog 的过渡 + 浏览器布局都完成才有尺寸，
    // rAF 一个帧不够 —— 量到 0x0 时 fitView 会把图缩成一团。
    setTimeout(() => void fitView({ padding: 0.2 }), 120)
  } catch (e) {
    error.value = String(e)
  } finally {
    loading.value = false
  }
}

onMounted(load)
onMounted(() => void loadWorkModes())

/** 加一个节点：落在画布中央附近，避免全叠一起。 */
async function addStep(type: StepType) {
  if (!graph.value) return
  const title =
    type === 'switch_mode' ? '切模式' : type === 'send_command' ? '发指令' : '用户对话'
  try {
    const step = await api.createStep(props.roleId, { type, title, config: {} })
    await load()
    // 新建后立刻打开编辑弹窗，省一次点击
    const fresh = stepMap.value.get(step.id)
    if (fresh) editing.value = fresh
    emit('changed')
  } catch (e) {
    error.value = String(e)
  }
}

/** 拖拽新建连线的终点落在某个节点上：落库。 */
async function onConnect(params: { source: string; target: string }) {
  if (params.source === params.target) return
  try {
    await api.createConnect(props.roleId, {
      source_step_id: params.source,
      target_step_id: params.target,
    })
    await load()
  } catch (e) {
    error.value = String(e)
    await load()
  }
}

/** Backspace 删连线 → 同步后端。走 changes 流：`edges-delete` 在 vue-flow v1 不保证派发。 */
async function onEdgesChange(changes: EdgeChange[]) {
  if (!changes.some((c) => c.type === 'remove')) return
  for (const c of changes) {
    if (c.type !== 'remove' || !('id' in c)) continue
    try {
      await api.deleteConnect(c.id)
    } catch (e) {
      error.value = String(e)
    }
  }
  await load()
}

/** Backspace 删节点 → 后端级联删它的连线（repository 里做了）。 */
async function onNodesChange(changes: NodeChange[]) {
  if (!changes.some((c) => c.type === 'remove')) return
  for (const c of changes) {
    if (c.type !== 'remove' || !('id' in c)) continue
    try {
      await api.deleteStep(c.id)
    } catch (e) {
      error.value = String(e)
    }
  }
  await load()
  emit('changed')
}

/** 设为 start 节点。 */
async function setStart(stepId: string) {
  try {
    await api.setStartStep(props.roleId, stepId)
    await load()
    emit('changed')
  } catch (e) {
    error.value = String(e)
  }
}

/** 所有可选模型（摊平 providers）。 */
const allModels = computed(() =>
  (props.providers ?? []).flatMap((p) =>
    p.models.map((m) => ({ id: m.id, label: `${p.label} · ${m.label}` })),
  ),
)

/** 「直达」的候选项：别的 user_talk 节点（不能跳自己）。 */
const otherUserTalkSteps = computed(() =>
  (graph.value?.steps ?? []).filter(
    (s) => s.type === 'user_talk' && s.id !== editing.value?.id,
  ),
)

/** 工作模式候选：switch_mode 节点用。拉不到就只是空列表，不挡编辑。 */
async function loadWorkModes(): Promise<void> {
  try {
    const res = await fetch('/api/work-modes')
    if (res.ok) workModes.value = await res.json()
  } catch (e) {
    console.warn('加载工作模式失败:', e)
  }
}

// ── 右侧「模式」栏：模式的增改入口 ──────────────────────────────────────
// 流图里的「切模式」节点只能选模式，模式本体在这儿编辑。

/** 模式编辑弹窗：`null` = 关闭；`''` = 新建。 */
const editingModeId = ref<string | null>(null)
const showModeEditor = ref(false)

function openModeEditor(id: string | null): void {
  if (!id) {
    ElMessage.warning('请先在下拉里选择一个模式')
    return
  }
  editingModeId.value = id
  showModeEditor.value = true
}

/** 新建模式：先建一个空壳，再交给编辑器改名字和放行。 */
async function createMode(): Promise<void> {
  try {
    const res = await fetch('/api/work-modes', {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ name: '新模式', tool_auto_run: {} }),
    })
    if (!res.ok) throw new Error(await res.text())
    const m: { id: string } = await res.json()
    await loadWorkModes()
    openModeEditor(m.id)
  } catch (e) {
    error.value = String(e)
  }
}

/** 模式保存后：刷新列表（名字可能改了）。 */
async function onModeSaved(): Promise<void> {
  await loadWorkModes()
}

/** 会话默认值：编辑 send_command 时，未填的项用它兜底。 */
const sd = computed(() => props.sessionDefaults)

/** 编辑弹窗保存。 */
async function saveStep(payload: {
  title: string
  config: Record<string, unknown>
}) {
  const step = editing.value
  if (!step) return
  try {
    await api.updateStep(step.id, payload)
    editing.value = null
    await load()
  } catch (e) {
    error.value = String(e)
  }
}

/** 双击连线改 label。 */
async function onEdgeDblClick(edgeId: string) {
  const cur = edges.value.find((e) => e.id === edgeId)
  const next = window.prompt('这个出口的显示名（留空 = 用下游节点标题）', String(cur?.label ?? ''))
  if (next === null) return
  try {
    await api.updateConnect(edgeId, { label: next })
    await load()
  } catch (e) {
    error.value = String(e)
  }
}

</script>

<template>
  <div class="flow-editor">
    <header class="bar">
      <!-- 没有「流程名」了：这张图的名字就是角色名，在角色设置里改 -->
      <span class="flow-owner">
        这是「{{ roles.find(r => r.id === props.roleId)?.name ?? '当前角色' }}」的流
      </span>
      <div class="spacer" />
      <button type="button" class="btn add" @click="addStep('user_talk')">＋ 用户对话</button>
      <button type="button" class="btn add" @click="addStep('switch_mode')">＋ 切模式</button>
      <button type="button" class="btn add" @click="addStep('send_command')">＋ 发指令</button>
      <span class="sep" />
      <button type="button" class="btn" @click="fitView({ padding: 0.2 })">适配视图</button>
    </header>

    <p v-if="error" class="err">{{ error }}</p>

    <div class="canvas-row">
    <div class="stage">
      <VueFlow
        :id="FLOW_ID"
        v-model:nodes="nodes"
        v-model:edges="edges"
        class="canvas"
        :min-zoom="0.2"
        :max-zoom="1.6"
        fit-view-on-init
        :default-viewport="{ zoom: 0.9 }"
        @connect="onConnect"
        @edges-change="onEdgesChange"
        @nodes-change="onNodesChange"
        @edge-double-click="(e) => onEdgeDblClick(e.edge.id)"
      >
      <template #node-flow-user="slotProps">
        <FlowUserNode
          v-bind="slotProps"
          @edit="editing = stepMap.get(slotProps.id) ?? null"
          @set-start="setStart(slotProps.id)"
        />
      </template>
      <template #node-flow-role="slotProps">
        <FlowSwitchRoleNode v-bind="slotProps" @edit="editing = stepMap.get(slotProps.id) ?? null" />
      </template>
      <template #node-flow-command="slotProps">
        <FlowCommandNode v-bind="slotProps" @edit="editing = stepMap.get(slotProps.id) ?? null" />
      </template>
      <MiniMap />
      </VueFlow>

      <div v-if="!loading && graph && graph.steps.length === 0" class="empty">
        <p class="empty-title">还没有节点</p>
        <p class="empty-tip">用上方「＋ 用户对话 / 切角色 / 发指令」添加，拖节点右侧圆点到另一个节点即可连线。</p>
        <p class="empty-tip">user_talk 节点上可以「设为 start」，它决定了流程从哪儿开始。</p>
      </div>
    </div>

    <!-- 右侧「模式」栏：模式本体的增改入口。图里的「切模式」节点只负责选。 -->
    <aside class="modes">
      <header class="modes-head">
        <span class="modes-title">模式</span>
        <button type="button" class="btn mini" @click="createMode">＋ 新建</button>
      </header>
      <p class="modes-tip">决定「元工具间接调用」放行哪些工具。</p>
      <ul class="mode-list">
        <li v-for="m in workModes" :key="m.id" class="mode-item">
          <span class="mode-name" :title="m.id">{{ m.name }}</span>
          <button type="button" class="mode-edit" title="编辑此模式" @click="openModeEditor(m.id)">
            ✏️
          </button>
        </li>
        <li v-if="workModes.length === 0" class="modes-hint">还没有模式。</li>
      </ul>
    </aside>
    </div>

    <!-- 节点编辑弹窗：三种类型各一套表单，靠 step.type 切换 -->
    <div v-if="editing" class="modal-mask" @click.self="editing = null">
      <div class="modal">
        <h3>{{ editing.type === 'user_talk' ? '用户对话' : editing.type === 'switch_mode' ? '切模式' : '发指令' }}</h3>
        <label>标题
          <input :value="editing.title" @input="editing.title = ($event.target as HTMLInputElement).value" />
        </label>
        <label v-if="editing.type === 'switch_mode'">工作模式
          <div class="mode-pick">
            <select
              :value="String(editing.config.mode_id ?? '')"
              @change="editing.config = { ...editing.config, mode_id: ($event.target as HTMLSelectElement).value || undefined }"
            >
              <option value="">选择工作模式</option>
              <option v-for="m in workModes" :key="m.id" :value="m.id">{{ m.name }}</option>
            </select>
            <button
              type="button"
              class="btn"
              title="编辑选中的模式"
              @click="openModeEditor(String(editing.config.mode_id ?? ''))"
            >✏️ 编辑</button>
          </div>
          <div v-if="!metaEnabled" class="modes-hint">
            ⚠️ 当前角色没开「元工具」，模型看不见 tool.invoke —— 这个节点切了也不会有任何效果。
          </div>
        </label>
        <!--
          用户对话节点：出口不只有连线，还可以直连任意一个别的 user_talk 节点。
          「用户在这里聊完，直接跳去那一站」—— 连一堆中间连线表达不了这件事。
        -->
        <label v-if="editing.type === 'user_talk'">直达节点（可选）
          <select
            :value="String(editing.config.jump_to ?? '')"
            @change="editing.config = { ...editing.config, jump_to: ($event.target as HTMLSelectElement).value || undefined }"
          >
            <option value="">不直达（只走连线）</option>
            <option v-for="s in otherUserTalkSteps" :key="s.id" :value="s.id">
              {{ s.title || '未命名' }}
            </option>
          </select>
        </label>
        <template v-if="editing.type === 'send_command'">
          <label>指令内容
            <textarea
              rows="4"
              :value="String(editing.config.content ?? '')"
              @input="editing.config = { ...editing.config, content: ($event.target as HTMLTextAreaElement).value }"
            />
          </label>
          <label>最多跑几轮
            <input
              type="number"
              :value="editing.config.max_loops ?? ''"
              @input="editing.config = { ...editing.config, max_loops: Number(($event.target as HTMLInputElement).value) || undefined }"
            />
          </label>
          <!-- 下面几项留空 = 跑的时候按会话当时的实时状态补（见后端 start_turn）。 -->
          <label class="chk">
            <input
              type="checkbox"
              :checked="editing.config.thinking === true"
              @change="editing.config = { ...editing.config, thinking: ($event.target as HTMLInputElement).checked }"
            />
            <span>开启思考（默认跟随会话：{{ sd?.thinking ? '开' : '关' }}）</span>
          </label>
          <label>信任度档位
            <select
              :value="editing.config.trust_level ?? ''"
              @change="editing.config = { ...editing.config, trust_level: ($event.target as HTMLSelectElement).value === '' ? undefined : Number(($event.target as HTMLSelectElement).value) }"
            >
              <option value="">跟随会话（{{ sd?.trust_level ?? '默认' }} 档）</option>
              <option v-for="l in [1,2,3,4,5]" :key="l" :value="l">{{ l }} 档</option>
            </select>
          </label>
          <label>模型
            <select
              :value="String(editing.config.model_id ?? '')"
              @change="editing.config = { ...editing.config, model_id: ($event.target as HTMLSelectElement).value || undefined }"
            >
              <option value="">跟随会话（{{ sd?.model_id ?? '默认' }}）</option>
              <option v-for="m in allModels" :key="m.id" :value="m.id">{{ m.label }}</option>
            </select>
          </label>
        </template>
        <footer>
          <button type="button" class="btn" @click="editing = null">取消</button>
          <button type="button" class="btn primary" @click="saveStep({ title: editing.title, config: editing.config })">保存</button>
        </footer>
      </div>
    </div>

    <WorkModeEditorDialog
      v-model="showModeEditor"
      :mode-id="editingModeId"
      :all-tools="allTools ?? []"
      @saved="onModeSaved"
    />
  </div>
</template>

<style scoped>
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
.name {
  width: 220px;
  padding: 4px 8px;
  border: 1px solid var(--ds-border);
  border-radius: var(--ds-r-sm);
  background: var(--ds-surface);
  color: inherit;
  font-weight: 600;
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
.modal-mask {
  position: fixed;
  inset: 0;
  z-index: 50;
  display: flex;
  align-items: center;
  justify-content: center;
  background: rgba(0, 0, 0, 0.4);
}
.modal {
  width: 420px;
  max-height: 80vh;
  overflow: auto;
  padding: 16px 20px;
  border-radius: var(--ds-r-lg);
  background: var(--ds-surface);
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
.btn.primary {
  border-color: var(--ds-primary, #4f8cff);
  background: var(--ds-primary, #4f8cff);
  color: #fff;
}
</style>
