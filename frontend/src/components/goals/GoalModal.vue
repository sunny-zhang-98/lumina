<script setup lang="ts">
/**
 * 目标弹窗 —— 新建/编辑共用，字段：标题 + 描述。
 * 由父页调用 open(goal?) 打开，保存成功后 emit saved 让父页刷新。
 */
import { ref } from 'vue'
import { ElDialog } from 'element-plus'
import { ElMessageBox } from 'element-plus'
import 'element-plus/es/components/dialog/style/css'
import { createGoal, listGoals, setGoalStatus, updateGoal, type ExpGoal } from '@/api/experience-graph'
import { useModal } from '@/composables/useModalScope'
import { GOAL_STATUS_COLOR } from '@/views/experience/shared'

const emit = defineEmits<{ saved: [] }>()

const visible = ref(false)
useModal(visible)
const saving = ref(false)
const error = ref('')
const title = ref('')
const description = ref('')
const status = ref('open')
/** 成本两个数用字符串承接输入，保存时转数字（空/非法当 0）。 */
const timeCost = ref('')
const moneyCost = ref('')
/** 三个度数（空字符串 = 不是行动来源的节点） */
const urgency = ref('')
const importance = ref('')
const difficulty = ref('')
const editId = ref<number | null>(null)
/** 嵌套父目标：null = 顶层。新建时默认取当前所在层。 */
const parentId = ref<number | null>(null)
/** 「所属父目标」下拉候选（排除自身及其子树，防选成环）。 */
const parentOptions = ref<{ id: number; title: string; depth: number }[]>([])

const STATUSES = ['open', 'doing', 'done', 'dropped', 'planned'] as const
const STATUS_LABEL: Record<string, string> = {
  open: '未开始',
  doing: '进行中',
  done: '已完成',
  dropped: '已放弃',
  planned: '计划中',
}

/** `currentParentId` = 弹窗打开时所在的层，作为新建目标的默认父级。 */
function open(goal?: ExpGoal, currentParentId?: number | null): void {
  editId.value = goal?.id ?? null
  parentId.value = goal ? goal.parent_id : (currentParentId ?? null)
  title.value = goal?.title ?? ''
  description.value = goal?.description ?? ''
  status.value = goal?.status ?? 'open'
  timeCost.value = goal?.time_cost ? String(goal.time_cost) : ''
  moneyCost.value = goal?.money_cost ? String(goal.money_cost) : ''
  urgency.value = goal?.urgency ? String(goal.urgency) : ''
  importance.value = goal?.importance ? String(goal.importance) : ''
  difficulty.value = goal?.difficulty ? String(goal.difficulty) : ''
  error.value = ''
  visible.value = true
  void loadParentOptions()
}

/**
 * 拉全部目标，拼成带缩进层级的下拉候选。
 *
 * 编辑态要排除「自己 + 自己的子树」——挂到自己子树下会成环。
 */
async function loadParentOptions(): Promise<void> {
  const all = await listGoals().catch(() => ({ goals: [] as ExpGoal[] }))
  const childrenOf = new Map<number | null, ExpGoal[]>()
  for (const g of all.goals) {
    const list = childrenOf.get(g.parent_id) ?? []
    list.push(g)
    childrenOf.set(g.parent_id, list)
  }
  /** 自己及全部后代的 id 集合（编辑态要排除）。 */
  const banned = new Set<number>()
  if (editId.value !== null) {
    const stack = [editId.value]
    while (stack.length) {
      const id = stack.pop()!
      if (banned.has(id)) continue
      banned.add(id)
      for (const c of childrenOf.get(id) ?? []) stack.push(c.id)
    }
  }
  const out: { id: number; title: string; depth: number }[] = []
  const walk = (parent: number | null, depth: number): void => {
    for (const g of childrenOf.get(parent) ?? []) {
      if (!banned.has(g.id)) out.push({ id: g.id, title: g.title, depth })
      walk(g.id, depth + 1)
    }
  }
  walk(null, 0)
  parentOptions.value = out
}

async function save(): Promise<void> {
  if (!title.value.trim()) {
    error.value = '标题不能为空'
    return
  }
  saving.value = true
  error.value = ''
  try {
    const body = {
      title: title.value.trim(),
      description: description.value,
      time_cost: Number(timeCost.value) || 0,
      money_cost: Number(moneyCost.value) || 0,
      parent_id: parentId.value,
      urgency: urgency.value ? Number(urgency.value) : null,
      importance: importance.value ? Number(importance.value) : null,
      difficulty: difficulty.value ? Number(difficulty.value) : null,
    }
    if (editId.value !== null) await updateGoal(editId.value, body)
    else await createGoal(body)
    visible.value = false
    emit('saved')
  } catch (e) {
    error.value = (e as Error).message
  } finally {
    saving.value = false
  }
}

/** 编辑态：点状态立即落库（与保存解耦）。 */
async function changeStatus(s: string): Promise<void> {
  if (editId.value === null || status.value === s) return
  error.value = ''
  try {
    await setGoalStatus(editId.value, s)
    status.value = s
    emit('saved')
    // 完成 或 放弃 都算「结了」，都可能让父目标凑齐条件
    if (s === 'done' || s === 'dropped') void confirmAncestors(editId.value)
  } catch (e) {
    error.value = (e as Error).message
  }
}

/** 本次会话已经问过的父目标 —— 同一个父只问一次，不反复烦。 */
const askedParents = new Set<number>()

/**
 * 子目标刚变 done：沿父链往上检查「子目标全部完成但自己还没 done」的父目标，
 * 弹确认窗问要不要一起标完成，确认后接着问它自己的父。
 */
async function confirmAncestors(startId: number): Promise<void> {
  let cur = startId
  for (let depth = 0; depth < 20; depth++) {
    const all = await listGoals().catch(() => null)
    if (!all) return
    const pid = all.goals.find((g) => g.id === cur)?.parent_id ?? null
    if (pid === null) return
    const parent = all.goals.find((g) => g.id === pid)
    if (!parent || parent.status === 'done' || askedParents.has(pid)) return
    const kids = all.goals.filter((g) => g.parent_id === pid)
    // 没有子目标（不该发生）或有子目标还没完成 → 不打扰
    // dropped 与 done 等价：放弃的子目标也算「结了」
    const settled = (s: string): boolean => s === 'done' || s === 'dropped'
    if (!kids.length || kids.some((k) => !settled(k.status))) return
    askedParents.add(pid)
    try {
      await ElMessageBox.confirm(
        `「${parent.title}」的子目标已全部完成，是否把它也标记为已完成？`,
        '子目标已全部完成',
        { confirmButtonText: '标记为已完成', cancelButtonText: '先不', type: 'success' },
      )
    } catch {
      return // 用户选「先不」→ 到此为止
    }
    try {
      await setGoalStatus(pid, 'done')
      emit('saved')
    } catch (e) {
      error.value = (e as Error).message
      return
    }
    cur = pid
  }
}

defineExpose({ open })
</script>

<template>
  <ElDialog
    v-model="visible"
    :title="editId !== null ? '编辑目标' : '＋ 新目标'"
    width="560px"
    top="8vh"
    append-to-body
    destroy-on-close
    :close-on-click-modal="false"
  >
    <div class="modal-body">
      <div v-if="error" class="alert alert-error">{{ error }}</div>
      <label>标题 <span class="required">*</span></label>
    <el-input v-model="title" placeholder="例如：掌握经验系统" />

    <div v-if="editId !== null">
      <label>状态</label>
      <div class="status-row">
        <button
          v-for="s in STATUSES"
          :key="s"
          type="button"
          class="chip status-chip"
          :class="{ active: status === s }"
          :style="{ '--chip-color': GOAL_STATUS_COLOR[s] }"
          @click="changeStatus(s)"
        >{{ STATUS_LABEL[s] }}</button>
      </div>
    </div>

    <label>所属父目标</label>
    <el-select v-model="parentId" class="parent-select">
      <el-option label="（顶层）" :value="null" />
      <el-option
        v-for="o in parentOptions"
        :key="o.id"
        :label="'　'.repeat(o.depth) + o.title"
        :value="o.id"
      />
    </el-select>

    <label>描述</label>
    <el-input v-model="description" type="textarea" :rows="3" placeholder="这个目标是什么" />

    <div class="cost-row">
      <div>
        <label>时间成本（小时）</label>
        <el-input v-model="timeCost" type="number" min="0" step="0.5" placeholder="0" />
      </div>
      <div>
        <label>钱成本（元）</label>
        <el-input v-model="moneyCost" type="number" min="0" step="100" placeholder="0" />
      </div>
    </div>

    <div class="cost-row">
      <div>
        <label>紧急度（1-5）</label>
        <el-input v-model="urgency" type="number" min="1" max="5" placeholder="空" />
      </div>
      <div>
        <label>重要度（1-5）</label>
        <el-input v-model="importance" type="number" min="1" max="5" placeholder="空" />
      </div>
      <div>
        <label>难度（1-5）</label>
        <el-input v-model="difficulty" type="number" min="1" max="5" placeholder="空" />
      </div>
    </div>

    <p class="hint">依赖关系（拆解边）在目标图右侧面板里添加。</p>
    </div>

    <template #footer>
      <button type="button" class="ds-btn ds-btn--ghost" @click="visible = false">取消</button>
      <button type="button" class="ds-btn ds-btn--primary" :disabled="saving" @click="save">
        {{ saving ? '保存中…' : '保存' }}
      </button>
    </template>
  </ElDialog>
</template>

<style scoped>
label {
  display: block;
  margin: 0.8rem 0 0.25rem;
  font-weight: 600;
  font-size: 0.9rem;
}
label:first-child {
  margin-top: 0;
}
input[type='text'],
textarea {
  width: 100%;
}
.hint {
  color: var(--ds-text-dim);
  font-size: 13px;
}
.parent-select {
  width: 100%;
}
.status-row {
  display: flex;
  gap: 8px;
  flex-wrap: wrap;
}
.chip {
  border: 1px solid var(--ds-border-strong);
  border-radius: var(--ds-r-lg);
  padding: 4px 14px;
  background: var(--ds-surface);
  cursor: pointer;
  font-size: 13px;
}
.chip.active {
  background: var(--ds-primary);
  color: var(--ds-surface);
  border-color: var(--ds-primary);
}
.status-chip {
  color: var(--chip-color);
  border-color: var(--chip-color);
}
.status-chip.active {
  background: var(--chip-color);
  border-color: var(--chip-color);
  color: var(--ds-surface);
}
.cost-row {
  display: flex;
  gap: 12px;
}
.cost-row > div {
  flex: 1;
}
</style>
