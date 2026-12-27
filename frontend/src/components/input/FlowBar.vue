<script setup lang="ts">
/**
 * 流程条：运行时头顶一行显示「进行中 + 当前节点」，后面紧跟下游卡片（流待选）；
 * 否则只留入口（编辑流程）。属于输入模式的一部分。
 *
 * 流程状态不用 props 传 —— 直接读 `useFlowEditor()` 的单例（ChatView 建的），
 * 少一层透传。
 */
import { computed, nextTick, ref, watch } from 'vue'
import { getFlowEditor } from '@/composables/useFlowEditor'
import { useChatSession } from '@/stores/session'
import SceneDialog from '@/components/flow/SceneDialog.vue'
import type { FlowChainNode, StepType } from '@/api/flow'

defineProps<{
  /** 当前会话 id（null = 还没建，整条不渲染） */
  sessionId: string | null
}>()

// 单例由上层（ChatView）创建，这里只读。
const flow = getFlowEditor()!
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
const inputRef = ref<HTMLInputElement | null>(null)
/** 场景弹窗：新建 / 编辑共用。`dialogScene` 非空 = 编辑该场景，空 = 新建。 */
const showSceneDialog = ref(false)
const dialogScene = ref<string | null>(null)

/** 链上这一项是不是当前节点（改名的可点范围只在它上面）。 */
function isCurrent(n: { step_id: string }): boolean {
  return n.step_id === flow.flowState?.current_step?.id
}

/** 链节点上的文字：`类型：标题`。 */
// 只在显示层用，不写进 sop.yaml —— 新建节点的默认标题是 `useSopDraft` 的 `DEFAULT_TITLE`，用途不同。
const TYPE_LABEL: Record<StepType, string> = {
  user_talk: '用户对话',
  send_command: '发指令',
  switch_mode: '切模式',
  scene: '场景',
  prune: '清理',
  tool_call: '调用工具',
}

function typeText(n: FlowChainNode): string {
  const label = TYPE_LABEL[n.type] ?? n.type
  return `${label}：${n.title || '未命名节点'}`
}

async function startEdit(): Promise<void> {
  if (!flow.flowState?.current_step) return
  draft.value = flow.flowState.current_step.title ?? ''
  editing.value = true
  await nextTick()
  inputRef.value?.focus()
  inputRef.value?.select()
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
  await flow.renameNode(session.sopName, step.id, t)
}

/** Esc 取消 —— 挂到 `keydown.esc` 上（Element 的 input 会冒泡）。 */
function onKeydown(e: KeyboardEvent): void {
  if (e.key === 'Escape') {
    e.stopPropagation()
    cancelEdit()
  }
}

/**
 * 链默认滚到最右端（最新/待选的节点那边）。
 * 用 scrollLeft 而不是 justify-content: flex-end —— 后者在溢出时会吃掉左侧滚动。
 */
const chainEl = ref<HTMLDivElement | null>(null)
watch(
  () => chain.value.length,
  async () => {
    await nextTick()
    const el = chainEl.value
    if (el) el.scrollLeft = el.scrollWidth
  },
  { immediate: true },
)
</script>

<template>
  <!-- 待选行：只有当前节点有多个 next 才出现 -->
  <div v-if="sessionId && flow.flowChoices.length" class="flow-bar">
    <span class="flow-hint">流程待选：</span>
    <button
      v-for="(c, i) in flow.flowChoices"
      :key="`${flow.choiceEpoch}-${c.target_step_id}`"
      :style="{ animationDelay: `${i * 60}ms` }"
      type="button"
      class="flow-choice"
      :class="`t-${c.type}`"
      @click="flow.pickChoice(c, sessionId)"
    >{{ c.label || c.title }}<span
      v-if="c.target_scene && c.target_scene !== flow.flowState?.scene"
      class="choice-scene"
    > · {{ c.target_scene }}</span></button>
  </div>

  <!-- 第二行：编辑按钮 + 流程链（走过的 → 当前 → 即将执行，一条线穿起来）。
       待选的「点哪个」在上面那行；这里只给「我现在在哪、下一步有哪些」一个
       一眼看完的图。 -->
  <div v-if="sessionId" class="flow-chain-row">
    <span v-if="flow.flowState?.scene" class="scene-chip">
      {{ flow.flowState.scene }}
    </span>
    <button
      type="button"
      class="flow-edit"
      title="编辑当前 SOP 的场景"
      @click="dialogScene = flow.flowState?.scene ?? null; showSceneDialog = true"
    ><Icon name="edit" :size="12" /></button>
    <button
      type="button"
      class="flow-edit"
      title="新建场景"
      @click="dialogScene = null; showSceneDialog = true"
    ><Icon name="plus" :size="12" /></button>
    <div v-if="chain.length" ref="chainEl" class="flow-chain">
      <template v-for="(n, i) in chain" :key="`${n.step_id}-${i}`">
        <span v-if="i > 0" class="chain-link" aria-hidden="true" />
        <!-- 当前节点：就地改名（点名字变输入框，Enter / 失焦提交，Esc 取消） -->
        <input
          v-if="editing && isCurrent(n)"
          ref="inputRef"
          v-model="draft"
          class="chain-node-input"
          type="text"
          @keydown.enter.prevent="commitEdit"
          @keydown="onKeydown"
          @blur="commitEdit"
        />
        <span
          v-else
          class="chain-node"
          :class="[
            `t-${n.type}`,
            { 'is-current': isCurrent(n), 'is-pending': n.pending },
          ]"
          :title="isCurrent(n) ? '点击改名' : typeText(n)"
          @click="isCurrent(n) && startEdit()"
        >{{ typeText(n) }}</span>
      </template>
    </div>
    <span v-if="flow.awaitingInput" class="flow-hint">在等你的输入，回车继续</span>
    <span v-else-if="flow.flowHint" class="flow-hint flow-hint-warn">{{ flow.flowHint }}</span>
  </div>

  <SceneDialog
    v-model="showSceneDialog"
    :sop-name="session.sopName"
    :scene="dialogScene"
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

/* 当前 scene：钉在链最左的小标签 */
.scene-chip {
  display: inline-flex;
  align-items: center;
  gap: 3px;
  flex-shrink: 0;
  padding: 2px 6px;
  border: 1px solid #12897F;
  border-radius: var(--ds-r-sm);
  background: color-mix(in srgb, #12897F 10%, var(--ds-surface));
  color: #12897F;
  font-weight: 600;
}

.flow-chain {
  display: flex;
  align-items: center;
  flex-wrap: nowrap;
  gap: 0;
  font-size: 12px;
  overflow-x: auto;
  min-width: 0;
  scrollbar-width: none; /* 保留滚动，只是不显示滚动条 */
  -ms-overflow-style: none;
}
.flow-chain::-webkit-scrollbar {
  display: none;
}

.chain-node {
  flex-shrink: 0;
  /* 加了「类型：」前缀后变长，160px 会把标题挤没 —— 放宽到 220px */
  max-width: 220px;
  padding: 2px 6px;
  border: 1px solid var(--ds-border);
  border-radius: var(--ds-r-sm);
  background: var(--ds-surface);
  color: var(--ds-text-dim);
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}

/* 走过的：颜色压暗，它是历史、不是现在 */
.chain-node.t-scene { border-color: #12897F; }
.chain-node.t-send_command { border-color: var(--ds-success); }
.chain-node.t-switch_mode { border-color: var(--ds-accent); }
.chain-node.t-prune { border-color: var(--ds-danger); }

/* 当前：主角，实心 + 高亮 */
.chain-node.is-current {
  background: color-mix(in srgb, var(--ds-primary, #4f8cff) 16%, var(--ds-surface));
  border-color: var(--ds-primary, #4f8cff);
  color: var(--ds-text);
  font-weight: 600;
}

/* 即将执行：虚线框，还没走到 */
.chain-node.is-pending {
  border-style: dashed;
  color: var(--ds-text-dim);
}

/* 连线：短横 + 箭头，把节点串成一串 */
.chain-link {
  flex: 0 0 40px;
  height: 1px;
  background: var(--ds-text-dim);
  position: relative;
}
.chain-link::after {
  content: '';
  position: absolute;
  right: 0;
  top: 50%;
  width: 0;
  height: 0;
  border-left: 4px solid var(--ds-text-dim);
  border-top: 3px solid transparent;
  border-bottom: 3px solid transparent;
  transform: translateY(-50%);
}

/* 流程条（流待选）──────────────────────────────────────────────────────── */

/* 当前节点改名：链上的字直接变输入框，跟着 `.chain-node` 那套尺寸走。
   只用下划线 —— 有框会让人以为是「另一个节点」而不是「正在改的这个」。 */
.chain-node-input {
  font: inherit;
  font-weight: 600;
  font-size: 12px;
  line-height: 1.4;
  color: var(--ds-text);
  background: transparent;
  border: none;
  border-bottom: 1px solid var(--ds-primary, #4f8cff);
  border-radius: 0;
  padding: 1px 2px;
  min-width: 80px;
  max-width: 220px;
  outline: none;
}
.chain-node.is-current {
  cursor: text;
}
.chain-node.is-current:hover {
  background: color-mix(in srgb, var(--ds-primary, #4f8cff) 26%, var(--ds-surface));
}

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
  /* 每次「新一次待选」都重播（见 useFlowEditor 的 choiceEpoch） */
  animation: flow-choice-in 240ms ease-out both;
}

/* 跨场景出口：scene 名用暗一点的绿色缀在按钮尾部 */
.choice-scene {
  color: #12897F;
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
  border-left-color: #12897F;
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
