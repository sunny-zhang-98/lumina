<script setup lang="ts">
/**
 * 流程条：运行时头顶一行显示「进行中 + 当前节点」，后面紧跟下游卡片（流待选）；
 * 否则只留入口（编辑流程）。属于输入模式的一部分。
 *
 * 流程状态不用 props 传 —— 直接读 `useFlowStore()`，少一层透传。
 */
import { computed, nextTick, ref, watch } from 'vue'
import { ElMessage, ElMessageBox } from 'element-plus'
import { useFlowStore } from '@/stores/flow'
import { useChatSession } from '@/stores/session'
import SceneDialog from '@/components/flow/SceneDialog.vue'
import SceneToolsDialog from '@/components/flow/SceneToolsDialog.vue'
import FlowChain from '@/components/flow/FlowChain.vue'
import StepEditPopover from '@/components/flow/StepEditPopover.vue'
import type { FlowChainNode } from '@/api/flow'
import * as flowApi from '@/api/flow'
import { deleteStep, getScene, listScenes } from '@/api/sop'
import type { StepDraft } from '@/components/flow/StepEditPopover.vue'

defineProps<{
  /** 当前会话 id（null = 还没建，整条不渲染） */
  sessionId: string | null
}>()

// 流程状态在 store 里，任何组件直接读。
const flow = useFlowStore()
const session = useChatSession()

/** 链：后端排好序的「走过 + 当前 + 待选」。空链时不画。 */
const chain = computed(() => flow.flowState?.chain ?? [])

/**
 * 当前节点「就地改名」：点名字 → 变成输入框，Enter / 失焦提交，Esc 取消。
 *
 * 只改 `title`，不动流程走向。空名字不提交（防手滑把节点改没名字）。
 */
const editing = ref(false)
const draft = ref('')
/** 链组件（滚动到最右端、改名时聚焦输入框都靠它）。 */
const chainRef = ref<InstanceType<typeof FlowChain> | null>(null)
/** 场景弹窗：新建 / 编辑共用。`dialogScene` 非空 = 编辑该场景，空 = 新建。 */
const showSceneDialog = ref(false)
const dialogScene = ref<string | null>(null)
/** 工具清单面板：显示栈合并后的工具。 */
const showToolsDialog = ref(false)

/** 链上这一项是不是当前节点（改名的可点范围只在它上面）。 */
function isCurrent(n: { step_id: string }): boolean {
  return n.step_id === flow.flowState?.current_step?.id
}

// ── 节点编辑 ──

/** 正在编辑的节点。 */
const editStep = ref<StepDraft | null>(null)
const showStepPopover = ref(false)
/** 面板锚点（节点元素的位置，面板出现在其上方）。 */
const editAnchor = ref<{ x: number; y: number } | null>(null)

/** 出口候选：场景名 → 该场景的节点。 */
const nodesByScene = ref<Record<string, { id: string; title: string }[]>>({})

/** 场景列表：出口第一级下拉的候选（含自己）。 */
const sceneNames = ref<string[]>([])

/** 拉一次场景 → 节点表（出口下拉用）。每次打开面板刷一遍。 */
async function loadSceneNodes(): Promise<void> {
  if (!session.sopName) return
  const list = await listScenes(session.sopName)
  sceneNames.value = list.map(s => s.name)
  const out: Record<string, { id: string; title: string }[]> = {}
  for (const s of list) {
    out[s.name] = s.chain.map(c => ({ id: c.id, title: c.title }))
  }
  nodesByScene.value = out
}

/** 场景弹窗里改了场景（重命名 / 删除 / 保存）：刷新出口下拉和当前流程状态。 */
function onSceneDialogChanged(): void {
  void loadSceneNodes()
  if (session.id) void flow.refreshFlowState(session.id)
}

/** 拉当前节点的完整 step（`flow_state.current_step` 不带 `next`）。 */
async function loadStepDetail(stepId: string): Promise<StepDraft | null> {
  const sop = session.sopName
  if (!sop) return null
  const list = await listScenes(sop)
  const owner = list.find(s => s.chain.some(c => c.id === stepId))
  if (!owner) return null
  const spec = await getScene(sop, owner.name)
  const s = spec.steps.find(x => x.id === stepId)
  if (!s) return null
  return { id: s.id, type: s.type, title: s.title, config: s.config ?? {}, next: s.next ?? [] }
}

function onPickNode(n: FlowChainNode, e?: MouseEvent): void {
  const r = (e?.target as HTMLElement | null)?.getBoundingClientRect()
  editAnchor.value = r ? { x: r.left + r.width / 2, y: r.top } : null
  void (async () => {
    const [detail] = await Promise.all([loadStepDetail(n.step_id), loadSceneNodes()])
    if (!detail) {
      ElMessage.error('读取节点失败')
      return
    }
    editStep.value = detail
    showStepPopover.value = true
  })()
}

async function onSaveStep(d: StepDraft): Promise<void> {
  const ok = await flow.saveStep(session.sopName, d.id, {
    type: d.type,
    title: d.title,
    config: d.config,
    next: d.next.map((n) => ({ scene: n.scene ?? null, node: n.node ?? null })),
  })
  if (!ok) return
  ElMessage.success('已保存')
  showStepPopover.value = false
  editStep.value = null
}

function onDeleteStep(id: string, mode: 'self' | 'cascade'): void {
  void (async () => {
    const sop = session.sopName
    if (!sop) return
    try {
      await ElMessageBox.confirm(
        mode === 'self'
          ? '只删除这个节点，前后的连线会自动接上。'
          : '删除这个节点会连同它下游的所有分支一起删除，且无法恢复。',
        mode === 'self' ? '删除自己' : '删除下游',
        { type: 'warning', confirmButtonText: '删除', cancelButtonText: '取消' },
      )
    } catch {
      return
    }
    try {
      await deleteStep(sop, id, mode)
    } catch (e) {
      ElMessage.error(`删除节点失败：${e instanceof Error ? e.message : String(e)}`)
      return
    }
    ElMessage.success('已删除')
    editStep.value = null
    showStepPopover.value = false
    await flow.refreshFlowState(session.id)
    await loadSceneNodes()
  })()
}

/** 待选卡片上的栈操作符号：`>>` push / `>` replace / `>|` reset。 */
const OP_SYMBOL: Record<string, string> = { push: '>>', replace: '>', reset: '>|' }
const OP_TITLE: Record<string, string> = {
  push: '压入栈并进入（>>）',
  replace: '替换栈顶并进入（>）',
  reset: '重置栈并进入（>|）',
}

/** 正在删除的边（`${step_id}:${index}`），防重复点。 */
const deletingKey = ref<string | null>(null)

/**
 * 删除当前节点的一条出口边。
 *
 * 只从 `current_step.next` 里去掉这一条 → `PATCH steps/{id}`（`next` 传数组，
 * 不传 `null`）→ 重拉 `flow_state`。**删完 `next_index` 会变**，必须重拉，
 * 不能拿旧列表接着点。
 */
async function onDeleteChoice(index: number): Promise<void> {
  const sop = session.sopName
  const cur = flow.flowState?.current_step
  if (!sop || !cur) return
  const key = `${cur.id}:${index}`
  if (deletingKey.value) return
  deletingKey.value = key
  try {
    const detail = await loadStepDetail(cur.id)
    if (!detail) {
      ElMessage.error('读取节点失败')
      return
    }
    const next = detail.next.filter((_, i) => i !== index)
    const ok = await flow.saveStep(sop, cur.id, {
      type: detail.type,
      title: detail.title,
      config: detail.config ?? {},
      next: next.map(n => ({ scene: n.scene ?? null, node: n.node ?? null })),
    })
    if (ok) ElMessage.success('已删除该待选')
  } finally {
    deletingKey.value = null
  }
}

async function startEdit(): Promise<void> {
  if (!flow.flowState?.current_step) return
  draft.value = flow.flowState.current_step.title ?? ''
  editing.value = true
}

function cancelEdit(): void {
  editing.value = false
  draft.value = ''
}

async function commitEdit(): Promise<void> {
  if (!editing.value) return
  const step = flow.flowState?.current_step
  const t = draft.value.trim()
  editing.value = false
  // 没变 / 空 → 当作取消，不发请求
  if (!step || !t || t === (step.title ?? '')) return
  // `flow_state.current_step.type` 是宽类型（含 scene / prune），
  // 但 SOP 节点的 type 只有这三种。
  if (step.type !== 'user_talk' && step.type !== 'send_command' && step.type !== 'tool_call') return
  await flow.saveStep(session.sopName, step.id, {
    type: step.type,
    title: t,
    config: step.config ?? {},
    // 不传 next = 沿用原来的出口（`flow_state.current_step` 里也没有 next）。
    next: null,
  })
}

/** Esc 取消 —— Esc / Enter / 失焦都归 `FlowChain` 自己处理，这里只接事件。 */

/** 场景栈（底 → 顶），栈顶 = 当前场景。没拉到就退回单场景。 */
const sceneStack = computed<string[]>(() => {
  const st = flow.flowState?.scene_stack
  if (st?.length) return st
  return flow.flowState?.scene ? [flow.flowState.scene] : []
})

/** 栈底再往下没有东西 → `<<` 置灰。 */
const canPop = computed(() => sceneStack.value.length > 1)

/**
 * 链默认滚到最右端（最新/待选的节点那边）。
 * 用 scrollLeft 而不是 justify-content: flex-end —— 后者在溢出时会吃掉左侧滚动。
 */
watch(
  () => chain.value.length,
  async () => {
    await nextTick()
    const el = chainRef.value?.$el as HTMLElement | undefined
    if (el) el.scrollLeft = el.scrollWidth
  },
  { immediate: true },
)
</script>

<template>
  <!-- 待选行：只有当前节点有多个 next 才出现 -->
  <div v-if="sessionId && flow.flowChoices.length" class="flow-bar">
    <span class="flow-hint">流程待选：</span>
    <span
      v-for="(c, i) in flow.flowChoices"
      :key="`${flow.choiceEpoch}-${c.next_index}-${c.target_step_id}`"
      class="flow-choice-wrap"
      :style="{ animationDelay: `${i * 60}ms` }"
    >
      <button
        type="button"
        class="flow-choice"
        :class="`t-${c.type}`"
        :title="c.op ? OP_TITLE[c.op] ?? '' : undefined"
        @click="flow.pickChoice(c, sessionId)"
      ><span v-if="c.op" class="choice-op">{{ OP_SYMBOL[c.op] ?? c.op }}</span>{{ c.label || c.title }}<span
        v-if="c.target_scene && c.target_scene !== flow.flowState?.scene"
        class="choice-scene"
      > · {{ c.target_scene }}</span></button>
      <button
        type="button"
        class="flow-choice-del"
        :disabled="deletingKey !== null"
        title="删除这个待选"
        @click.stop="onDeleteChoice(c.next_index)"
      >×</button>
    </span>
  </div>

  <!-- 第二行：编辑按钮 + 流程链（走过的 → 当前 → 即将执行，一条线穿起来）。
       待选的「点哪个」在上面那行；这里只给「我现在在哪、下一步有哪些」一个
       一眼看完的图。 -->
  <div v-if="sessionId" class="flow-chain-row">
    <span v-if="sceneStack.length" class="scene-stack" title="场景栈（左 → 右，最右 = 当前）。悬停场景名可替换 / 弹到它">
      <template v-for="(s, i) in sceneStack" :key="`${s}-${i}`">
        <span v-if="i > 0" class="stack-sep" aria-hidden="true" />
        <el-popover
          v-if="i < sceneStack.length - 1"
          trigger="hover"
          placement="top"
          :width="80"
          :show-arrow="true"
        >
          <template #reference>
            <span class="stack-chip">{{ s }}</span>
          </template>
          <div class="stack-menu">
            <button
              type="button"
              class="stack-menu-item"
              @click="flow.sceneStackOp('replace', s, sessionId)"
            >替换</button>
            <button
              type="button"
              class="stack-menu-item"
              @click="flow.sceneStackOp('pop_to', s, sessionId)"
            >弹到</button>
          </div>
        </el-popover>
        <span v-else class="stack-chip is-top">{{ s }}</span>
      </template>
      <button
        type="button"
        class="stack-op"
        :disabled="!canPop"
        title="弹出栈顶，回到上一层（<<）"
        @click="flow.sceneStackOp('pop', null, sessionId)"
      >&lt;&lt;</button>
    </span>
    <button
      type="button"
      class="flow-edit"
      title="编辑当前 SOP 的场景"
      @click="dialogScene = flow.flowState?.scene ?? null; showSceneDialog = true"
    ><Icon name="edit" :size="12" /></button>
    <SceneToolsDialog
      v-model="showToolsDialog"
      :stack="sceneStack"
      :tools="flow.flowState?.scene_tools ?? []"
      :resources="flow.flowState?.scene_resources ?? []"
      :resource-default="flow.flowState?.resource_default"
    >
      <template #reference>
        <button
          type="button"
          class="flow-edit"
          title="查看当前场景栈合并后的工具与资源规则"
        ><Icon name="tools" :size="12" /></button>
      </template>
    </SceneToolsDialog>
    <FlowChain
      v-if="chain.length"
      ref="chainRef"
      :nodes="chain"
      :current-id="flow.flowState?.current_step?.id ?? null"
      :editing-id="editing ? (flow.flowState?.current_step?.id ?? null) : null"
      :draft="draft"
      clickable
      @pick="onPickNode"
      @update:draft="v => (draft = v)"
      @commit="commitEdit"
      @cancel="cancelEdit"
    />
    <span v-if="flow.awaitingInput" class="flow-hint">在等你的输入，回车继续</span>
    <span v-else-if="flow.flowHint" class="flow-hint flow-hint-warn">{{ flow.flowHint }}</span>
  </div>

  <!-- 节点编辑气泡（临时：mock 数据，未接后端） -->
  <StepEditPopover
    v-model="showStepPopover"
    :step="editStep"
    :scene="flow.flowState?.scene ?? null"
    :scenes="sceneNames"
    :nodes-by-scene="nodesByScene"
    :anchor="editAnchor"
    @save="onSaveStep"
    @delete="onDeleteStep"
  />

  <SceneDialog
    v-model="showSceneDialog"
    :sop-name="session.sopName"
    :scene="dialogScene"
    @changed="onSceneDialogChanged"
  />
</template>

<style scoped>
/* 流程链：走过的 → 当前 → 即将执行，一条线穿起来（从左到右） ────────────── */

.flow-chain-row {
  display: flex;
  align-items: center;
  gap: 6px;
  margin-bottom: 8px;
  font-size: 12px;
  min-width: 0;
}

/* 场景栈：底 → 顶，整块一个浅底，节点之间用竖线分隔 */
.scene-stack {
  display: inline-flex;
  align-items: center;
  gap: 2px;
  flex-shrink: 0;
  height: 22px;
  padding: 0 4px;
  box-sizing: border-box;
  border-radius: var(--ds-r-sm);
  background: var(--ds-surface-2);
}

/* 悬停面板的内容（外框 / 定位 / 箭头交给 el-popover） */
.stack-menu {
  display: flex;
  flex-direction: column;
  min-width: 64px;
}

.stack-menu-item {
  padding: 3px 8px;
  border: 0;
  border-radius: calc(var(--ds-r-sm) - 1px);
  background: transparent;
  color: var(--ds-text);
  font-size: 12px;
  text-align: left;
  white-space: nowrap;
  cursor: pointer;
}

.stack-menu-item:hover {
  background: color-mix(in srgb, var(--ds-primary) 12%, var(--ds-surface));
  color: var(--ds-primary);
}

.stack-sep {
  width: 1px;
  height: 12px;
  margin: 0 2px;
  background: var(--ds-border);
  flex-shrink: 0;
}

.stack-chip {
  display: inline-flex;
  align-items: center;
  height: 22px;
  box-sizing: border-box;
  padding: 0 6px;
  border: 0;
  border-radius: var(--ds-r-sm);
  background: transparent;
  color: var(--ds-text);
  font-size: 12px;
  line-height: 1;
  max-width: 120px;
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}

.stack-chip.is-top {
  font-weight: 600;
}

.stack-chip:hover {
  color: var(--ds-primary, #4f8cff);
}

.stack-op {
  margin-left: 2px;
  padding: 2px 5px;
  border: 0;
  border-radius: var(--ds-r-sm);
  background: transparent;
  color: var(--ds-text-dim);
  font-size: 12px;
  cursor: pointer;
}

.stack-op:disabled {
  opacity: 0.35;
  cursor: default;
}

/* 流程链的样式在 `components/flow/FlowChain.vue`（和场景候选共用一份）。 */

/* 流程条（流待选）──────────────────────────────────────────────────────── */

.flow-bar {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 6px;
  margin-bottom: 8px;
  font-size: 12px;
}
.flow-hint {
  color: var(--ds-text-dim);
}
/* 没有出口卡片时的原因说明：要显眼，否则用户以为是卡死了 */
.flow-hint-warn {
  color: var(--ds-warning);
  font-size: 11px;
  max-width: 420px;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.flow-choice {
  padding: 4px 10px;
  border: 1px solid var(--ds-border);
  border-left: 3px solid var(--ds-primary, #4f8cff);
  border-radius: var(--ds-r-sm);
  background: var(--ds-surface);
  color: inherit;
  font-size: 12px;
  cursor: pointer;
  /* 每次「新一次待选」都重播（见 flow store 的 choiceEpoch） */
  animation: flow-choice-in 240ms ease-out both;
}

/* 卡片外壳：主按钮 + 右侧删除按钮。动画在壳上，两个按钮一起进场 */
.flow-choice-wrap {
  position: relative;
  display: inline-flex;
  align-items: stretch;
  animation: flow-choice-in 240ms ease-out both;
}

/* 栈操作符号徽章：`>>` / `>` / `>|`，等宽小字缀在卡片开头 */
.choice-op {
  margin-right: 4px;
  font-family: ui-monospace, SFMono-Regular, Menlo, monospace;
  font-size: 11px;
  color: var(--ds-primary);
  opacity: 0.85;
}

/* 删除按钮：默认不占位（透明），悬停卡片才显形 */
.flow-choice-del {
  position: absolute;
  top: -6px;
  right: -6px;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  width: 16px;
  height: 16px;
  padding: 0;
  border: 1px solid var(--ds-border);
  border-radius: 50%;
  background: var(--ds-surface);
  color: var(--ds-text-dim);
  font-size: 11px;
  line-height: 1;
  cursor: pointer;
  opacity: 0;
  transition: opacity 120ms ease-out;
}

.flow-choice-wrap:hover .flow-choice-del,
.flow-choice-del:focus-visible {
  opacity: 1;
}

.flow-choice-del:hover {
  color: var(--ds-danger, #e5484d);
  border-color: var(--ds-danger, #e5484d);
}

.flow-choice-del:disabled {
  cursor: default;
  opacity: 0.4;
}

/* 触屏没有 hover：删除按钮常显 */
@media (hover: none) {
  .flow-choice-del { opacity: 1; }
}

/* 跨场景出口：scene 名用主色缀在按钮尾部 */
.choice-scene {
  color: var(--ds-primary);
  opacity: 0.85;
}

/*
 * 待选进场。`both` 不能省：animation-delay 那段时间要保持在 `from` 的透明态，
 * 否则整排会先出现、再消失、再淡入 —— 闪一下比不动还难看。
 */
@keyframes flow-choice-in {
  from { opacity: 0; transform: translateX(-6px); }
  to   { opacity: 1; transform: none; }
}

/* 关掉动效的用户不要这批动画 */
@media (prefers-reduced-motion: reduce) {
  .flow-choice { animation: none; }
}
.flow-choice:hover {
  background: color-mix(in srgb, var(--ds-primary, #4f8cff) 10%, var(--ds-surface));
}
.flow-choice.t-switch_mode {
  border-left-color: var(--ds-accent);
}
/* 场景节点：和「切模式」的紫区分开 —— 两件事现在分开了，颜色也该分开 */
.flow-choice.t-scene {
  border-left-color: var(--ds-primary);
}
.flow-choice.t-send_command {
  border-left-color: var(--ds-success);
}
.flow-choice.t-prune {
  border-left-color: var(--ds-danger);
}
/* 编辑流程：钉在行首的小方块图标。和 `.flow-status` 同高，不额外撑行 */
.flow-edit {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  width: 22px;
  height: 22px;
  padding: 0;
  border: 1px solid var(--ds-border);
  border-radius: var(--ds-r-sm);
  background: transparent;
  color: var(--ds-text-dim);
  cursor: pointer;
  flex-shrink: 0;
}
.flow-edit:hover {
  color: var(--ds-primary, #4f8cff);
  border-color: var(--ds-primary, #4f8cff);
}
</style>
