/**
 * 策略弹窗：管理「某个角色的某个工具」的两条策略链。
 *
 * 左栏 = 三个 tab：危险检测（全局生效，只读展示 + 新建）、黑名单、白名单。
 *        危险检测按策略自身的 tool 命中即生效，不参与绑定；黑白名单按工具绑定。
 * 右栏 = 选中策略的脚本与用例。链改动只存在副本里，点「保存链」才写回角色；脚本/用例改动即时生效。
 */
<script setup lang="ts">
import { ref, computed, onMounted, watch, onBeforeUnmount } from 'vue'
import { ElDialog } from 'element-plus'
import 'element-plus/es/components/dialog/style/css'
import {
  listPolicies,
  createPolicy,
  updatePolicy,
  deletePolicy,
  addCase,
  updateCase,
  deleteCase,
  testPolicy,
  type Expect,
  type Policy,
  type PolicyCase,
  type PolicyKind,
} from '@/api/policy'
import CaseTable from './CaseTable.vue'
import CasePicker from './CasePicker.vue'
import LuaEditor from './LuaEditor.vue'

const props = defineProps<{
  visible: boolean
  toolName: string
  policyIds: string[]
}>()

const emit = defineEmits<{
  close: []
  save: [policyIds: string[]]
}>()

/** ElDialog 的双向绑定，桥接到 `visible` prop / `close` 事件。 */
const dialogVisible = computed({
  get: () => props.visible,
  set: (v: boolean) => {
    if (!v) emit('close')
  },
})

/** 可绑定的两条链：只有 blacklist / whitelist。danger 是全局的，不绑定。 */
type ChainKind = 'blacklist' | 'whitelist'
const KINDS: ChainKind[] = ['blacklist', 'whitelist']
const chainLabel: Record<ChainKind, string> = {
  blacklist: '黑名单（自动工具）',
  whitelist: '白名单（询问工具）',
}
const chains = ref<Record<ChainKind, string[]>>({ blacklist: [], whitelist: [] })

/** 左栏 tab：危险检测 + 两条链，一次只显示一块 */
type TabKind = 'danger' | ChainKind
const TABS: TabKind[] = ['danger', 'blacklist', 'whitelist']
const tabLabel: Record<TabKind, string> = {
  danger: '危险检测',
  blacklist: '黑名单',
  whitelist: '白名单',
}
const activeTab = ref<TabKind>('danger')

/** 弹窗打开时锁定 body 滚动，防止滚轮穿透到背景页面 */
watch(
  () => props.visible,
  (v) => {
    document.body.style.overflow = v ? 'hidden' : ''
  },
  { immediate: true },
)
onBeforeUnmount(() => {
  document.body.style.overflow = ''
})
const all = ref<Policy[]>([])
const selected = ref<string | null>(null)
const draft = ref('')
const saving = ref(false)
const cases = ref<PolicyCase[]>([])
const report = ref<Record<string, boolean>>({})
const showPicker = ref(false)
const picking = ref(false)
/** 右栏名称输入（选中策略的名称，可改名） */
const draftName = ref('')
/** 新建策略表单 */
const newName = ref('')
const newScript = ref('')

/** 当前正在新建的策略 kind（danger / blacklist / whitelist） */
const createKind = ref<PolicyKind>('blacklist')

const sel = computed(() => all.value.find(p => p.id === selected.value))
const entry = (id: string) => all.value.find(p => p.id === id)

/** 全局危险策略：本工具的 danger 策略自动生效，无需绑定 —— 直接从全量里筛 */
const globalDanger = computed(() =>
  all.value.filter(p => p.kind === 'danger' && p.tool === props.toolName),
)

/** 重拉全量（含用例）。
 *  全量用于解析链里已有的 id；穿梭框候选再由 `poolOf` 按当前工具过滤。 */
async function reload(): Promise<void> {
  const list = await listPolicies()
  all.value = list.map(e => e.policy)
  if (selected.value) {
    cases.value = list.find(e => e.policy.id === selected.value)?.cases ?? []
  }
}

/** 穿梭框候选池：仅本工具、对应 kind 的策略。
 *  不变量：策略必须绑定具体工具，tool 为空的策略一律非法，不进入候选。 */
function poolOf(kind: ChainKind): Policy[] {
  return all.value.filter(p => p.kind === kind && p.tool === props.toolName)
}

function pick(id: string): void {
  selected.value = id
  draft.value = entry(id)?.script ?? ''
  draftName.value = entry(id)?.name ?? ''
  cases.value = []
  report.value = {}
  void reload()
}

/** 新建策略：danger 全局生效，其余归到对应链 */
function startCreate(kind: PolicyKind): void {
  createKind.value = kind
  newName.value = ''
  newScript.value =
    kind === 'danger'
      ? 'function check(params)\n  return "safe"\nend\n'
      : 'function check(params)\n  return "pass"\nend\n'
  picking.value = true
}

/** 新建策略并（非 danger 时）自动挂到对应链尾 */
async function createAndAdd(): Promise<void> {
  if (!newName.value.trim()) return
  const kind = createKind.value
  const p = await createPolicy({
    name: newName.value.trim(),
    tool: props.toolName,
    kind,
    script: newScript.value,
  })
  picking.value = false
  await reload()
  // danger 不进链，只刷新列表；黑/白名单自动挂到链尾
  if (kind !== 'danger') chains.value[kind].push(p.id)
  pick(p.id)
}

async function saveScript(): Promise<void> {
  const p = sel.value
  if (!p) return
  saving.value = true
  try {
    await updatePolicy(p.id, {
      name: draftName.value.trim() || p.name,
      tool: props.toolName,
      kind: p.kind,
      script: draft.value,
    })
    await reload()
  } finally {
    saving.value = false
  }
}

async function del(): Promise<void> {
  const p = sel.value
  if (!p || !confirm(`删除策略「${p.name}」？`)) return
  await deletePolicy(p.id)
  for (const k of KINDS) chains.value[k] = chains.value[k].filter(id => id !== p.id)
  selected.value = null
  draft.value = ''
  cases.value = []
  await reload()
}

async function runTest(): Promise<void> {
  const p = sel.value
  if (!p) return
  const r = await testPolicy(p.id)
  const m: Record<string, boolean> = {}
  for (const c of r.results) m[c.case_id] = c.ok
  report.value = m
}

async function addOne(): Promise<void> {
  const p = sel.value
  if (!p) return
  await addCase(p.id, {
    params: {},
    expect: p.kind === 'danger' ? 'safe' : 'pass',
  })
  await reload()
}

/** 从历史挑一条参数，直接加成用例 */
async function addFromHistory(params: unknown, expect: Expect): Promise<void> {
  const p = sel.value
  if (!p) return
  await addCase(p.id, { params, expect })
  showPicker.value = false
  await reload()
}

async function setExpect(id: string, expect: Expect): Promise<void> {
  await updateCase(id, { expect })
  cases.value = cases.value.map(c => (c.id === id ? { ...c, expect } : c))
}

async function delCase(id: string): Promise<void> {
  await deleteCase(id)
  cases.value = cases.value.filter(c => c.id !== id)
}

onMounted(async () => {
  await reload()
  // 按 kind 把 policyIds 分到黑/白两条链。danger 已改为全局生效，不再绑定到工具，
  // 旧数据里挂在本工具上的 danger id 在此丢弃 —— 保存链时它们不会回写。
  const buckets: Record<ChainKind, string[]> = { blacklist: [], whitelist: [] }
  for (const id of props.policyIds) {
    const p = all.value.find(x => x.id === id)
    // 策略已不存在，或 tool 为空（非法归属）→ 视为脏数据丢弃
    if (!p || !p.tool) continue
    if (p.kind === 'blacklist' || p.kind === 'whitelist') buckets[p.kind].push(id)
  }
  chains.value = buckets
})
</script>

<template>
  <ElDialog
    v-model="dialogVisible"
    width="calc(100vw - 100px)"
    top="6vh"
    append-to-body
    destroy-on-close
    class="policy-dialog"
  >
    <template #header>
      <div class="modal-header">
        <div class="header-text">
          <h2>策略 · {{ props.toolName }}</h2>
          <p class="header-sub">危险检测（全局自动生效）→ 黑名单 / 白名单（按工具绑定）</p>
        </div>
      </div>
    </template>
      <div class="modal-body">
        <div class="left">
          <div class="tab-head">
            <button
              v-for="t in TABS"
              :key="t"
              class="tab-btn"
              :class="{ active: activeTab === t }"
              @click="activeTab = t"
            >{{ tabLabel[t] }}</button>
          </div>

          <!-- 危险检测：全局生效，不参与绑定，只读展示 + 新建 -->
          <div v-show="activeTab === 'danger'" class="chain-block">
            <div class="chain-title">
              危险检测 <small>全局 · 自动生效</small>
            </div>
            <div v-if="globalDanger.length === 0" class="empty">本工具无危险检测策略</div>
            <div
              v-for="p in globalDanger"
              :key="p.id"
              class="danger-row"
              :class="{ active: selected === p.id }"
              @click="pick(p.id)"
            >
              <span class="danger-mark">⚠</span>
              <span class="danger-name">{{ p.name }}</span>
            </div>
            <button class="btn btn-xs" @click="startCreate('danger')">＋ 新建危险策略</button>
          </div>

          <!-- 黑 / 白名单：穿梭框绑定 -->
          <template v-for="kind in KINDS" :key="kind">
          <div v-show="activeTab === kind" class="chain-block">
            <div class="chain-title">
              {{ chainLabel[kind] }}
              <small>{{ chains[kind].length }} 条</small>
            </div>
            <el-transfer
              v-model="chains[kind]"
              :data="poolOf(kind)"
              class="policy-transfer"
              filterable
              filter-placeholder="搜索策略"
              :titles="['未挂载', '已挂载']"
              :props="{ key: 'id', label: 'name' }"
            >
              <template #default="{ option }">
                <span class="tr-item" @click="pick(option.id)">{{ option.name }}</span>
              </template>
            </el-transfer>
            <div class="tr-ops">
              <button class="btn btn-xs" @click="startCreate(kind)">＋ 新建策略</button>
            </div>
          </div>
          </template>
        </div>
        <div class="right">
          <template v-if="picking">
            <h4 class="pname">新建策略 <small>{{ createKind }}</small></h4>
            <input v-model="newName" class="np-input" placeholder="策略名称" />
            <LuaEditor v-model="newScript" />
            <div class="row">
              <button class="btn btn-primary" @click="createAndAdd">💾 保存脚本并加入链</button>
              <button class="btn btn-ghost" @click="picking = false">取消</button>
            </div>
          </template>
          <template v-else-if="!sel">
            <div class="empty">点选左侧某个策略查看脚本和用例。</div>
          </template>
          <template v-else>
            <div class="row">
              <input v-model="draftName" class="np-input" placeholder="策略名称" />
              <small class="t">{{ sel.kind }}</small>
            </div>
            <LuaEditor v-model="draft" />
            <div class="row">
              <button class="btn btn-primary" :disabled="saving" @click="saveScript">💾 保存脚本</button>
              <button class="btn btn-danger" @click="del">🗑 删除策略</button>
            </div>
            <div class="row">
              <strong class="t">用例</strong>
              <button class="btn" @click="showPicker = !showPicker">＋ 从历史挑</button>
              <button class="btn" @click="addOne">＋ 加一条</button>
              <button class="btn" @click="runTest">▶ 跑全部</button>
            </div>
            <CasePicker
              v-if="showPicker"
              :kind="sel.kind"
              :tool="props.toolName"
              @close="showPicker = false"
              @add="addFromHistory"
            />
            <CaseTable
              :cases="cases"
              :kind="sel.kind"
              :resultMap="report"
              @update="setExpect"
              @remove="delCase"
            />
          </template>
        </div>
      </div>
    <template #footer>
      <div class="modal-footer">
        <span class="footer-hint">脚本与用例即时保存；链改动需点「保存链」写回角色</span>
        <div class="footer-actions">
          <button class="btn btn-ghost" @click="emit('close')">取消</button>
          <button class="btn btn-primary" @click="emit('save', KINDS.flatMap(k => chains[k].filter(Boolean)))">💾 保存链</button>
        </div>
      </div>
    </template>
  </ElDialog>
</template>

<style scoped>
:deep(.el-dialog__body) {
  padding: 0;
  flex: 1;
  min-height: 0;
  display: flex;
}
:deep(.el-dialog__header) {
  padding: 16px 24px 12px;
  margin: 0;
  border-bottom: 1px solid var(--ds-border);
}
.modal-header {
  display: flex;
  align-items: flex-start;
  justify-content: space-between;
  flex-shrink: 0;
}
.modal-header h2 {
  font-size: 1.3rem;
  margin: 0;
  letter-spacing: -0.01em;
  color: var(--ds-text-strong);
}
.header-sub {
  margin: 5px 0 0;
  font-size: 0.8rem;
  color: var(--ds-text-dim);
}
.modal-body {
  flex: 1;
  display: flex;
  gap: 20px;
  padding: 20px 30px;
  overflow: hidden;
  min-height: 0;
  height: 68vh;
}
.left {
  width: calc((100% - 20px) * 2 / 3);
  flex-shrink: 0;
  display: flex;
  flex-direction: column;
  gap: 16px;
  min-height: 0;
}
.tab-head {
  display: flex;
  gap: 4px;
  padding: 3px;
  border-radius: var(--ds-r-sm);
  background: var(--ds-surface-2);
  border: 1px solid var(--ds-border);
}
.tab-btn {
  flex: 1;
  padding: 6px 0;
  font-size: 0.8rem;
  font-family: inherit;
  color: var(--ds-text-dim);
  background: transparent;
  border: none;
  border-radius: calc(var(--ds-r-sm) - 2px);
  cursor: pointer;
  transition: background 0.15s, color 0.15s;
}
.tab-btn:hover {
  color: var(--ds-text);
}
.tab-btn.active {
  background: var(--ds-primary);
  color: #fff;
}
.chain-block {
  display: flex;
  flex-direction: column;
  gap: 8px;
  flex: 1;
  min-height: 0;
}
.chain-title {
  font-size: 0.78rem;
  font-weight: 600;
  color: var(--ds-text-dim);
  text-transform: uppercase;
  letter-spacing: .04em;
}
.chain-title small {
  font-weight: normal;
  text-transform: none;
  letter-spacing: 0;
  color: var(--ds-text-dim);
  margin-left: 4px;
}
/* ── 危险检测：只读行 ── */
.danger-row {
  display: flex;
  align-items: center;
  gap: 8px;
  padding: 7px 10px;
  border-radius: var(--ds-r-sm);
  background: var(--ds-danger-bg);
  border: 1px solid var(--ds-danger-border-soft);
  cursor: pointer;
  transition: border-color 0.15s;
}
.danger-row:hover,
.danger-row.active {
  border-color: var(--ds-danger-border);
}
.danger-mark {
  color: var(--ds-danger);
  font-size: 0.8rem;
}
.danger-name {
  font-size: 0.82rem;
  color: var(--ds-text);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
/* ── 穿梭框：撑满容器，两栏各半 ── */
.policy-transfer {
  display: flex;
  align-items: stretch;
  gap: 8px;
  width: 100%;
  flex: 1;
  min-height: 0;
}
.policy-transfer :deep(.el-transfer-panel) {
  flex: 1;
  min-width: 0;
  width: auto;
  display: flex;
  flex-direction: column;
  min-height: 0;
}
.policy-transfer :deep(.el-transfer__buttons) {
  display: flex;
  flex-direction: column;
  justify-content: center;
  gap: 6px;
  padding: 0;
  flex: 0 0 auto;
}
.policy-transfer :deep(.el-transfer-panel__body) {
  flex: 1;
  min-height: 0;
  overflow: auto;
}
/* ── 穿梭框 ── */
.tr-item {
  font-size: 0.8rem;
  cursor: pointer;
}
.tr-ops {
  display: flex;
  align-items: center;
  gap: 8px;
  flex-wrap: wrap;
}
.np-input {
  width: 100%;
  box-sizing: border-box;
  font-size: 0.85rem;
  padding: 7px 10px;
  border-radius: var(--ds-r-sm);
  border: 1px solid var(--ds-border);
  background: var(--ds-surface-2);
  color: var(--ds-text);
  font-family: inherit;
}
.right {
  flex: 1;
  display: flex;
  flex-direction: column;
  gap: 10px;
  min-width: 0;
  overflow-y: auto;
}
.pname {
  margin: 0 0 6px;
  font-size: 0.9rem;
  color: var(--ds-text-strong);
}
.pname small {
  color: var(--ds-text-dim);
  font-weight: normal;
  margin-left: 6px;
}
.row {
  display: flex;
  align-items: center;
  gap: 8px;
  margin: 4px 0;
}
.t {
  font-size: 0.8rem;
  color: var(--ds-text-dim);
}
.empty {
  color: var(--ds-text-dim);
  font-size: 0.8rem;
}
.modal-footer {
  display: flex;
  align-items: center;
  justify-content: space-between;
  padding: 14px 30px;
  border-top: 1px solid var(--ds-border);
  flex-shrink: 0;
}
.footer-hint {
  font-size: 0.78rem;
  color: var(--ds-text-dim);
}
.footer-actions {
  display: flex;
  gap: 8px;
}
</style>
