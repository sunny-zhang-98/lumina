<script setup lang="ts">
/**
 * 节点编辑面板（浮窗形态，配合 `FlowBar` 的节点使用）。
 *
 * 现在是**纯界面**：只编辑本地表单，保存 / 删除都 `emit` 出去，还没接后端。
 *
 * 顶部是 `el-tabs`，一个 tab = 一种节点类型。每种类型的 config 表单是独立组件：
 * - `user_talk`   → StepForms/UserTalkForm.vue    （没有配置项）
 * - `send_command`→ StepForms/SendCommandForm.vue
 * - `tool_call`   → StepForms/ToolCallForm.vue
 *
 * 出口 `next` 每项是一对 `(scene, node)`：scene 空 = 本场景，node 空 = 该场景入口。
 */
import { computed, onBeforeUnmount, onMounted, reactive, ref, watch } from 'vue'
import type { StepType } from '@/api/sop'
import UserTalkForm from '@/components/flow/stepForms/UserTalkForm.vue'
import SendCommandForm, { type SendCommandForm as SendCommandFormData } from '@/components/flow/stepForms/SendCommandForm.vue'
import ToolCallForm, { type ToolCallForm as ToolCallFormData } from '@/components/flow/stepForms/ToolCallForm.vue'

export interface StepDraft {
  id: string
  type: StepType
  title: string
  config: Record<string, unknown>
  next: { scene?: string | null; node?: string | null; op?: string | null }[]
}

const visible = defineModel<boolean>('modelValue', { default: false })

const props = withDefaults(
  defineProps<{
    /** 被编辑的节点（null = 面板不渲染）。 */
    step?: StepDraft | null
    /** 本场景名（出口里 `scene` 省略时指的就是它）。 */
    scene?: string | null
    /** 出口候选：场景名列表（含自己）。 */
    scenes?: string[]
    /** 场景名 → 该场景的节点列表，用于出口第二级下拉。 */
    nodesByScene?: Record<string, { id: string; title: string }[]>
    /** 面板锚点（节点元素的屏幕坐标），不提供就居中显示。 */
    anchor?: { x: number; y: number } | null
  }>(),
  { step: null, scene: null, scenes: undefined, nodesByScene: undefined, anchor: null },
)

const emit = defineEmits<{
  save: [draft: StepDraft]
  delete: [id: string, mode: 'self' | 'cascade']
}>()

const TYPE_LABEL: Record<StepType, string> = {
  user_talk: '用户对话',
  send_command: '发指令',
  tool_call: '调用工具',
}

/** 本地表单（和 step 解耦，保存时才 emit）。 */
const form = reactive<{
  title: string
  type: StepType
  /** `op` 是跨场景出口的来源记录（push / replace / reset），必须原样带回去。 */
  next: { scene: string; node: string; op?: string | null }[]
}>({
  title: '',
  type: 'user_talk',
  next: [],
})

/** 各类型各自的 config 表单对象（切换 tab 时互不干扰）。 */
const cmd = reactive<SendCommandFormData>({
  content: '',
  thinking: false,
  trust: 0,
  modelId: '',
  maxLoops: 0,
  keepTurn: false,
  attachInput: false,
  inputHint: '',
})

const tool = reactive<ToolCallFormData>({
  tool: '',
  paramsText: '{}',
})

function fill(step: StepDraft): void {
  const c = step.config ?? {}
  form.title = step.title ?? ''
  form.type = step.type
  form.next = (step.next ?? []).map((n) => ({
    scene: n.scene ?? '',
    node: n.node ?? '',
    op: n.op ?? null,
  }))

  cmd.content = typeof c.content === 'string' ? c.content : ''
  cmd.thinking = c.thinking === true
  cmd.trust = typeof c.trust_level === 'number' ? c.trust_level : 0
  cmd.modelId = typeof c.model_id === 'string' ? c.model_id : ''
  cmd.maxLoops = typeof c.max_loops === 'number' ? c.max_loops : 0
  cmd.keepTurn = c.keep_turn === true
  cmd.attachInput = c.attach_input === true
  cmd.inputHint = typeof c.input_hint === 'string' ? c.input_hint : ''

  tool.tool = typeof c.tool === 'string' ? c.tool : ''
  tool.paramsText = JSON.stringify(c.params ?? {}, null, 2)
}

watch(
  [visible, () => props.step],
  ([v, step]) => {
    if (v && step) {
      fill(step)
      snapshot.value = snapshotOf()
    }
  },
  { immediate: true },
)

const sceneOptions = computed(() => props.scenes ?? [])

/** 出口某一项里，选中的场景有哪些节点可选。 */
function nodeOptions(scene: string): { id: string; title: string }[] {
  const key = scene || (props.scene ?? '')
  return props.nodesByScene?.[key] ?? []
}

function addNext(): void {
  form.next.push({ scene: '', node: '', op: null })
}

function removeNext(i: number): void {
  form.next.splice(i, 1)
}

const canSave = computed(() => form.title.trim().length > 0)

/** 与打开面板时的快照比对，有改动才露「保存 / 取消」。 */
const snapshot = ref('')

function snapshotOf(): string {
  return JSON.stringify({
    title: form.title,
    type: form.type,
    next: form.next,
    cmd,
    tool,
  })
}

const dirty = computed(() => snapshot.value !== '' && snapshotOf() !== snapshot.value)

function submit(): void {
  if (!props.step || !canSave.value) return

  let config: Record<string, unknown> = {}
  if (form.type === 'send_command') {
    config = {
      content: cmd.content,
      thinking: cmd.thinking,
      trust_level: cmd.trust,
      model_id: cmd.modelId || null,
      keep_turn: cmd.keepTurn,
      attach_input: cmd.attachInput,
    }
    // 这两项后端口径是「写了才校验」：0 和空串都会被拒，所以留空就不写。
    if (cmd.maxLoops > 0) config.max_loops = cmd.maxLoops
    if (cmd.inputHint.trim()) config.input_hint = cmd.inputHint.trim()
  } else if (form.type === 'tool_call') {
    let params: unknown = {}
    try {
      params = tool.paramsText.trim() ? JSON.parse(tool.paramsText) : {}
    } catch {
      window.alert('params 不是合法 JSON')
      return
    }
    config = { tool: tool.tool.trim(), params }
  }

  emit('save', {
    id: props.step.id,
    type: form.type,
    title: form.title.trim(),
    config,
    next: form.next
      .filter((n) => n.scene || n.node)
      .map((n) => ({ scene: n.scene || null, node: n.node || null, op: n.op ?? null })),
  })
}

/** user_talk 有多个出口时，不能只删自己（分支会断）。 */
const canDeleteSelf = computed(
  () => !(form.type === 'user_talk' && form.next.filter((n) => n.scene || n.node).length > 1),
)

function onDelete(mode: 'self' | 'cascade'): void {
  if (props.step) emit('delete', props.step.id, mode)
}

/** 点面板外关闭（挂载时听 document）。 */
function onDocDown(e: MouseEvent): void {
  if (!visible.value) return
  const el = rootRef.value
  if (el && e.target instanceof Node && el.contains(e.target)) return
  visible.value = false
}

onMounted(() => document.addEventListener('mousedown', onDocDown, true))
onBeforeUnmount(() => document.removeEventListener('mousedown', onDocDown, true))

const rootRef = ref<HTMLElement | null>(null)

/** 面板出现在锚点正上方（bottom 对齐锚点顶部）。 */
const posStyle = computed<Record<string, string>>(() => {
  const a = props.anchor
  if (!a) return { left: '50%', top: '20%' }
  return {
    left: `${Math.max(8, a.x - 260)}px`,
    top: `${Math.max(8, a.y - 8)}px`,
    transform: 'translateY(-100%)',
  } as Record<string, string>
})
</script>

<template>
  <Teleport to="body">
    <div v-if="visible && step" ref="rootRef" class="ste-popper" :style="posStyle">
      <div class="ste-root">
        <!-- DOM 从上往下＝视觉从上往下。
             视觉从下往上：按钮栏 → 分段 → 标题 → 出口 → 配置 -->
        <!-- ── 配置表单（视觉最上面） ── -->
        <section class="ste-section ste-config">
          <span class="ste-sec-title">配置</span>
          <UserTalkForm v-if="form.type === 'user_talk'" />
          <SendCommandForm v-else-if="form.type === 'send_command'" v-model="cmd" />
          <ToolCallForm v-else-if="form.type === 'tool_call'" v-model="tool" />
        </section>

        <!-- ── 出口 ── -->
        <section class="ste-section">
          <div class="ste-sec-head">
            <span class="ste-sec-title">出口（next）</span>
            <el-button size="small" @click="addNext">＋ 加一条</el-button>
          </div>
          <p v-if="!form.next.length" class="ste-hint">没有出口 = 流程在这里结束。</p>
          <div v-for="(n, i) in form.next" :key="i" class="ste-next-row">
            <el-select v-model="n.scene" size="small" placeholder="本场景" clearable class="ste-next-scene">
              <el-option v-for="s in sceneOptions" :key="s" :label="s" :value="s" />
            </el-select>
            <el-select
              v-model="n.node"
              size="small"
              placeholder="该场景的入口"
              clearable
              filterable
              class="ste-next-node"
            >
              <el-option
                v-for="o in nodeOptions(n.scene)"
                :key="o.id"
                :label="o.title || o.id.slice(0, 8)"
                :value="o.id"
              />
            </el-select>
            <el-button size="small" text type="danger" @click="removeNext(i)">删</el-button>
          </div>
        </section>

        <div class="ste-row">
          <label class="ste-label">标题</label>
          <input v-model="form.title" class="ste-input" placeholder="节点显示名" />
          <span class="ste-id" :title="step.id">{{ step.id.slice(0, 8) }}</span>
        </div>

        <!-- 类型 = 分段控件（不用 el-tabs：它的 tab 条位置被内容区绑死） -->
        <div class="ste-seg" role="tablist">
          <button
            v-for="(label, t) in TYPE_LABEL"
            :key="t"
            type="button"
            role="tab"
            class="ste-seg-item"
            :class="{ 'is-active': form.type === t }"
            :aria-selected="form.type === t"
            @click="form.type = t"
          >{{ label }}</button>
        </div>

        <footer class="ste-foot">
          <el-tooltip
            :disabled="canDeleteSelf"
            content="用户对话节点有多个分支，不能只删自己"
            placement="top"
          >
            <span>
              <el-button
                size="small"
                text
                type="danger"
                :disabled="!canDeleteSelf"
                @click="onDelete('self')"
              >删自己</el-button>
            </span>
          </el-tooltip>
          <el-button size="small" text type="danger" @click="onDelete('cascade')">删除下游</el-button>
          <span class="ste-foot-spacer" />
          <template v-if="dirty">
            <el-button size="small" @click="visible = false">取消</el-button>
            <el-button size="small" type="primary" :disabled="!canSave" @click="submit">保存</el-button>
          </template>
        </footer>
      </div>
    </div>
  </Teleport>
</template>

<style scoped>
.ste-popper {
  position: fixed;
  z-index: 3000;
  width: 520px;
  max-height: 76vh;
  padding: 14px;
  border: 1px solid var(--ds-border);
  border-radius: var(--ds-r-md, 10px);
  background: var(--ds-surface);
  box-shadow: 0 10px 30px rgba(0, 0, 0, 0.18);
  /* overflow 不能是 auto：el-select 的下拉会被裁掉。内容超长时滚动交给面板内部区域 */
  overflow: visible;
}

.ste-root {
  display: flex;
  flex-direction: column;
  gap: 10px;
  max-height: 72vh;
  overflow-y: auto;
  font-size: 0.82rem;
  color: var(--ds-text);
}

.ste-id {
  font-family: var(--ds-font-mono);
  font-size: 0.72rem;
  color: var(--ds-text-dim);
}

.ste-row {
  display: flex;
  align-items: flex-start;
  gap: 8px;
}

.ste-label {
  flex: 0 0 64px;
  padding-top: 5px;
  font-size: 0.78rem;
  color: var(--ds-text-dim);
}

.ste-input {
  flex: 1;
  min-width: 0;
  padding: 5px 8px;
  border: 1px solid var(--ds-border);
  border-radius: var(--ds-r-sm);
  background: var(--ds-surface);
  color: var(--ds-text);
  font-size: 0.82rem;
}

.ste-hint {
  margin: 0;
  font-size: 0.75rem;
  color: var(--ds-text-dim);
}

/* 类型分段控件（替代 el-tabs：tab 条位置可以自由排） */
.ste-seg {
  display: flex;
  gap: 2px;
  padding: 2px;
  border: 1px solid var(--ds-border);
  border-radius: var(--ds-r-sm);
  background: var(--ds-surface-2);
}

.ste-seg-item {
  flex: 1;
  padding: 4px 8px;
  border: 0;
  border-radius: calc(var(--ds-r-sm) - 1px);
  background: transparent;
  color: var(--ds-text-dim);
  font-size: 0.8rem;
  cursor: pointer;
}

.ste-seg-item:hover {
  color: var(--ds-text);
}

.ste-seg-item.is-active {
  background: var(--ds-surface);
  color: var(--ds-text-strong, var(--ds-text));
  font-weight: 600;
  box-shadow: 0 1px 2px rgba(0, 0, 0, 0.1);
}

.ste-config {
  gap: 8px;
  padding-top: 0;
  border-top: 0;
}

.ste-section {
  display: flex;
  flex-direction: column;
  gap: 6px;
  padding-top: 8px;
  border-top: 1px solid var(--ds-border);
}

/* 第一块（配置）贴着面板顶，不要上面的分隔线 */
.ste-root > .ste-section:first-child {
  padding-top: 0;
  border-top: 0;
}

.ste-sec-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
}

.ste-sec-title {
  font-size: 0.78rem;
  font-weight: 600;
  color: var(--ds-text-dim);
}

.ste-next-row {
  display: flex;
  align-items: center;
  gap: 6px;
}

.ste-next-scene { flex: 0 0 40%; min-width: 0; }
.ste-next-node { flex: 1; min-width: 0; }

.ste-foot {
  display: flex;
  align-items: center;
  gap: 8px;
  padding-top: 8px;
  border-top: 1px solid var(--ds-border);
}

.ste-foot-spacer { flex: 1; }</style>
