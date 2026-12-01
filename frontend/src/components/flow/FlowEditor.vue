<script setup lang="ts">
/**
 * SOP 流程编辑器 —— vue-flow 画布 + 左侧节点面板。
 *
 * 数据流（和旧的「改一处发一次」不同）：
 * - 打开时 `getSop(name)` 拿原始 `SopSpec`，整份放进 `useSopDraft` 的草稿。
 * - **所有改动只改草稿**，一次请求都不发。
 * - 点「保存」才 `PUT /api/sops/{name}`，整份提交。
 * - 坐标不存文件，每次用 elkjs 重算。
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
import FlowUserNode from '@/components/flow/FlowUserNode.vue'
import FlowSwitchRoleNode from '@/components/flow/FlowSwitchRoleNode.vue'
import FlowCommandNode from '@/components/flow/FlowCommandNode.vue'
import FlowPruneNode from '@/components/flow/FlowPruneNode.vue'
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
const { fitView } = useVueFlow(FLOW_ID)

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
  const rawNodes: Node[] = s.nodes.map(n => ({
    id: n.id,
    type: n.type === 'switch_mode' ? 'flow-role' : n.type === 'send_command' ? 'flow-command' : n.type === 'prune' ? 'flow-prune' : 'flow-user',
    position: { x: 0, y: 0 },
    data: {
      type: n.type,
      title: n.title,
      config: n.config,
      isStart: s.entry === n.id,
      isCurrent: props.currentStepId === n.id,
    },
  }))
  // `next` 就是目标节点 id 的数组。过滤掉空值：elk 收到 id 为 null 会直接抛
  // `Id must be a string or an integer`，整张画布就崩了。
  const rawEdges: Edge[] = s.nodes.flatMap(n =>
    n.next
      .filter(Boolean)
      .map(target => ({ id: edgeId(n.id, target), source: n.id, target })),
  )
  const pos = await layoutLR(
    rawNodes.map(n => ({ id: n.id, width: 200, height: 70 })),
    rawEdges.map(e => ({ source: e.source, target: e.target })),
    { layerGap: 120, nodeGap: 70 },
  )
  const posMap = new Map(pos.map(p => [p.id, p]))
  for (const n of rawNodes) n.position = posMap.get(n.id) ?? { x: 0, y: 0 }
  nodes.value = rawNodes
  edges.value = rawEdges
  // 弹窗里的画布要等 el-dialog 过渡 + 布局完成才有尺寸，rAF 一帧不够。
  setTimeout(() => void fitView({ padding: 0.2 }), 120)
}

onMounted(async () => {
  const ok = await draftApi.load(props.sopName)
  if (!ok) return
  await render()
})

/** 加节点：只改草稿，立刻打开编辑弹窗。 */
function addStep(type: StepType): void {
  const id = draftApi.addNode(type)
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

/** 所有可选模型（摊平 providers）。 */
const allModels = computed(() =>
  (props.providers ?? []).flatMap(p =>
    p.models.map(m => ({ id: m.id, label: `${p.label} · ${m.label}` })),
  ),
)

/** 「直达」的候选项：别的 user_talk 节点（不能跳自己）。 */
const otherUserTalkSteps = computed(() =>
  (draft.value?.nodes ?? []).filter(s => s.type === 'user_talk' && s.id !== editingId.value),
)

/** 会话默认值。 */
const sd = computed(() => props.sessionDefaults)

// ── 节点编辑弹窗 ────────────────────────────────────────────────────────
//
// 弹窗里改的是本地副本，点「保存」才写回草稿 —— 取消不该留下痕迹。

const form = ref<{ title: string; config: Record<string, unknown> }>({ title: '', config: {} })

function openEditor(id: string): void {
  const n = nodeMap.value.get(id)
  if (!n) return
  editingId.value = id
  form.value = { title: n.title, config: JSON.parse(JSON.stringify(n.config ?? {})) }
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
      <button type="button" class="btn add" :disabled="loading" @click="addStep('send_command')">＋ 发指令</button>
      <button type="button" class="btn add" :disabled="loading" @click="addStep('prune')">＋ 清理</button>
      <span class="sep" />
      <button type="button" class="btn" @click="fitView({ padding: 0.2 })">适配视图</button>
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
          fit-view-on-init
          :default-viewport="{ zoom: 0.9 }"
          @connect="onConnect"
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
          <template #node-flow-role="slotProps">
            <FlowSwitchRoleNode v-bind="slotProps" @edit="openEditor(slotProps.id)" />
          </template>
          <template #node-flow-command="slotProps">
            <FlowCommandNode v-bind="slotProps" @edit="openEditor(slotProps.id)" />
          </template>
          <template #node-flow-prune="slotProps">
            <FlowPruneNode v-bind="slotProps" @edit="openEditor(slotProps.id)" />
          </template>
          <MiniMap />
        </VueFlow>

        <div v-if="!loading && draft && draft.nodes.length === 0" class="empty">
          <p class="empty-title">还没有节点</p>
          <p class="empty-tip">用上方「＋ 用户对话 / 切模式 / 发指令」添加，拖节点右侧圆点到另一个节点即可连线。</p>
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
            <button type="button" class="mode-edit" title="编辑此模式" @click="openModeEditor(m.id)">✏️</button>
          </li>
          <li v-if="modes.length === 0" class="modes-hint">还没有模式。</li>
        </ul>
      </aside>
    </div>

    <!-- 节点编辑弹窗：三种类型各一套表单，靠 editing.type 切换 -->
    <div v-if="editing && editingId" class="modal-mask" @click.self="editingId = null">
      <div class="modal">
        <h3>{{ editing.type === 'user_talk' ? '用户对话' : editing.type === 'switch_mode' ? '切模式' : editing.type === 'prune' ? '清理过程消息' : '发指令' }}</h3>
        <label>标题
          <input v-model="form.title" />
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
            >✏️ 编辑</button>
          </div>
          <div v-if="!metaEnabled" class="modes-hint">
            ⚠️ 这份 SOP 没开「元工具」，模型看不见 tool.invoke —— 这个节点切了也不会有任何效果。
          </div>
        </label>

        <label v-if="editing.type === 'prune'">清理范围
          <p class="modes-hint">
            把「最近一条场景记录之后」的消息里、没有打过标记的，全部标成删除。
            打了「保留」的不动，所以摘要节点产出的那条会活下来。
          </p>
        </label>

        <!--
          用户对话节点：出口不只有连线，还可以直连任意一个别的 user_talk 节点。
          「用户在这里聊完，直接跳去那一站」—— 连一堆中间连线表达不了这件事。
        -->
        <label v-if="editing.type === 'user_talk'">直达节点（可选）
          <select
            :value="String(form.config.jump_to ?? '')"
            @change="form.config = { ...form.config, jump_to: ($event.target as HTMLSelectElement).value || undefined }"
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
              :value="String(form.config.content ?? '')"
              @input="form.config = { ...form.config, content: ($event.target as HTMLTextAreaElement).value }"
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
    </div>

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
