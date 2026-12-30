<script setup lang="ts">
/**
 * 流程链：一条横向的「节点串」，`走过的 → 当前 → 即将执行`，节点之间用
 * 短横 + 箭头连线。
 *
 * `FlowBar` 和「场景候选」（`SceneCandidate`）共用这一份 —— 同一套视觉，
 * 两边看起来才是一回事。
 *
 * 只负责显示（+ 可选的点当前节点改名）。滚到最右端、点击等行为由调用方决定。
 */
import { computed, nextTick, ref, watch } from 'vue'
import type { FlowChainNode, StepType } from '@/api/flow'

const props = withDefaults(
  defineProps<{
    nodes: FlowChainNode[]
    /** 当前节点 id：它高亮，且只有它可点（改名）。不给 = 没有当前节点。 */
    currentId?: string | null
    /** 节点是否可点（点当前节点改名）。 */
    clickable?: boolean
    /** 文字用 `类型：标题` 还是只用标题。 */
    showType?: boolean
    /** 正在就地改名的节点 id：该节点渲染成输入框（v-model 走 `draft`）。 */
    editingId?: string | null
    /** 改名输入框的当前值。 */
    draft?: string
  }>(),
  { currentId: null, clickable: false, showType: true, editingId: null, draft: '' },
)

const emit = defineEmits<{
  /** 点了节点（调用方自己判断是不是当前节点）。 */
  pick: [node: FlowChainNode, event: MouseEvent]
  /** 改名输入框的内容变化（v-model:draft）。 */
  'update:draft': [value: string]
  /** 改名输入框回车 / 失焦 → 提交。 */
  commit: []
  /** 改名输入框 Esc → 取消。 */
  cancel: []
}>()

const TYPE_LABEL: Record<StepType, string> = {
  user_talk: '用户对话',
  send_command: '发指令',
  tool_call: '调用工具',
} as Record<StepType, string>

const TYPE_ICON: Record<StepType, string> = {
  user_talk: 'user',
  send_command: 'chat',
  tool_call: 'tools',
} as Record<StepType, string>

function typeIcon(n: FlowChainNode): string {
  return TYPE_ICON[n.type] ?? 'box'
}

function nodeText(n: FlowChainNode): string {
  if (!props.showType) return n.title || '未命名节点'
  const label = TYPE_LABEL[n.type] ?? n.type
  return `${label}：${n.title || '未命名节点'}`
}

const isCurrent = (n: FlowChainNode): boolean => !!props.currentId && n.step_id === props.currentId

const clickableClass = computed(() => props.clickable)

/** 改名输入框：Enter 提交、Esc 取消、失焦提交。 */
const inputRef = ref<HTMLInputElement | null>(null)

function isEditing(n: FlowChainNode): boolean {
  return !!props.editingId && n.step_id === props.editingId
}

function onKeydown(e: KeyboardEvent): void {
  if (e.key === 'Escape') {
    e.stopPropagation()
    e.preventDefault()
    emit('cancel')
  } else if (e.key === 'Enter') {
    e.preventDefault()
    emit('commit')
  }
}

/** 改名开始后自动聚焦并全选（调用方切 `editingId` 时触发）。 */
watch(
  () => props.editingId,
  async v => {
    if (!v) return
    await nextTick()
    inputRef.value?.focus()
    inputRef.value?.select()
  },
)

defineExpose({ inputRef })
</script>

<template>
  <div class="flow-chain">
    <template v-for="(n, i) in nodes" :key="`${n.step_id}-${i}`">
      <span v-if="i > 0" class="chain-link" aria-hidden="true" />
      <!-- 当前节点就地改名：点名字变输入框，Enter / 失焦提交，Esc 取消 -->
      <input
        v-if="isEditing(n)"
        ref="inputRef"
        class="chain-node-input"
        type="text"
        :value="draft"
        @input="emit('update:draft', ($event.target as HTMLInputElement).value)"
        @keydown="onKeydown"
        @blur="emit('commit')"
      />
      <span
        v-else
        class="chain-node"
        :class="[
          `t-${n.type}`,
          { 'is-current': isCurrent(n), 'is-pending': n.pending, 'is-clickable': clickableClass },
        ]"
        :title="nodeText(n)"
        @click="clickableClass && emit('pick', n, $event)"
      ><Icon v-if="showType" class="chain-node-icon" :name="typeIcon(n)" :size="12" /><span class="chain-node-title">{{ n.title || '未命名节点' }}</span></span>
    </template>
  </div>
</template>

<style scoped>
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
  display: inline-flex;
  align-items: center;
  gap: 3px;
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

.chain-node-title {
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
}

/* 当前：主角，实心 + 高亮 */
.chain-node.is-current {
  background: color-mix(in srgb, var(--ds-primary, #4f8cff) 16%, var(--ds-surface));
  border-color: var(--ds-primary, #4f8cff);
  color: var(--ds-text);
  font-weight: 600;
}
.chain-node.is-current.is-clickable { cursor: pointer; }
.chain-node.is-current.is-clickable:hover { filter: brightness(1.15); }

/* 即将执行：虚线框，还没走到 */
.chain-node.is-pending {
  border-style: dashed;
  color: var(--ds-text-dim);
}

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

/* 连线：短横 + 箭头，把节点串成一串 */.chain-link {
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
</style>
