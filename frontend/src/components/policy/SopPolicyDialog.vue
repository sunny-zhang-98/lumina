<script setup lang="ts">
/**
 * SOP 策略面板 —— 编辑某个工具绑定的策略（`sops/<sop>/policies/*.yaml`）。
 *
 * 嵌在场景编辑页里（不是弹窗）。策略没有 id，用**名字**当身份；一个策略一个文件。
 * 换 SOP / 换工具时按 `sop` 拉全量策略；新建 / 改脚本 / 删除都即时落盘。
 * 绑定关系（该工具挂哪些策略、顺序）由 `boundNames` 持有，
 * 点「确定」时通过 `save` 事件交回父组件。
 */
import { computed, ref, watch } from 'vue'
import { ElMessage } from 'element-plus'
import {
  listPolicies,
  createPolicy,
  updatePolicy,
  deletePolicy,
  type PolicyItem,
} from '@/api/items'
import LuaEditor from './LuaEditor.vue'

/** 三种策略，语义与后端 `agent::policy` 一致。 */
type PolicyKind = 'danger' | 'blacklist' | 'whitelist'
const KINDS: PolicyKind[] = ['danger', 'blacklist', 'whitelist']
const KIND_LABEL: Record<PolicyKind, string> = {
  danger: '危险检测',
  blacklist: '黑名单',
  whitelist: '白名单',
}
const KIND_HINT: Record<PolicyKind, string> = {
  danger: '按策略自身的 tool 命中即生效，不参与绑定。返回 safe / risky。',
  blacklist: '按工具绑定。返回 pass / ask / deny。',
  whitelist: '按工具绑定。返回 pass / ask / deny。',
}

const props = defineProps<{
  /** 所属 SOP。 */
  sop: string
  /** 当前在编辑哪个工具的策略。 */
  toolName: string
  /** 该工具已绑定的策略**名**（顺序即执行顺序）。 */
  boundNames: string[]
}>()

const emit = defineEmits<{
  close: []
  save: [names: string[]]
  /** 策略库有增删改（新建 / 删除），父组件该重拉列表。 */
  changed: []
}>()

/** 策略库：名字 → 策略。 */
const lib = ref<Record<string, PolicyItem>>({})
/** 当前工具的绑定（名字列表）。 */
const bound = ref<string[]>([])
/** 左栏 tab。 */
const tab = ref<PolicyKind>('danger')
/** 右栏选中的策略名。 */
const selName = ref<string | null>(null)
/** 右栏脚本草稿。 */
const draft = ref('')

/** 新建表单。 */
const creating = ref(false)
const newName = ref('')
const newKind = ref<PolicyKind>('blacklist')

async function reload(): Promise<void> {
  try {
    const list = await listPolicies(props.sop)
    const m: Record<string, PolicyItem> = {}
    for (const p of list) m[p.name] = p
    lib.value = m
  } catch (e) {
    ElMessage.error(`加载策略失败：${e instanceof Error ? e.message : String(e)}`)
  }
}

/** 换工具 / 换 SOP 就重新拉库。 */
watch(
  () => [props.sop, props.toolName],
  () => {
    lib.value = {}
    bound.value = [...props.boundNames]
    selName.value = null
    draft.value = ''
    creating.value = false
    tab.value = 'danger'
    void reload()
  },
  { immediate: true },
)

/** 某个 kind 下、本工具能用的策略名（danger 不分工具，按 tool 命中）。 */
function namesOf(kind: PolicyKind): string[] {
  return Object.entries(lib.value)
    .filter(([, p]) => p.kind === kind && p.tool === props.toolName)
    .map(([n]) => n)
    .sort((a, b) => a.localeCompare(b))
}

/** 当前 tab 下的候选。 */
const pool = computed(() => namesOf(tab.value))

/** 当前选中策略的定义。 */
const sel = computed(() => (selName.value ? (lib.value[selName.value] ?? null) : null))

/** 黑/白名单才参与绑定，danger 不参与。 */
const bindable = computed(() => tab.value !== 'danger')

function isBound(n: string): boolean {
  return bound.value.includes(n)
}

function pick(n: string): void {
  selName.value = n
  draft.value = lib.value[n]?.script ?? ''
  creating.value = false
}

function startCreate(): void {
  creating.value = true
  newKind.value = tab.value
  newName.value = ''
  selName.value = null
  draft.value =
    newKind.value === 'danger'
      ? 'function check(params)\n  return "safe"\nend\n'
      : 'function check(params)\n  return "pass"\nend\n'
}

/** 新建：写进后端（一个策略一个文件）；黑/白名单顺带挂到链尾。 */
async function createOne(): Promise<void> {
  const n = newName.value.trim()
  if (!n) {
    ElMessage.warning('名字不能为空')
    return
  }
  if (lib.value[n]) {
    // 名字即身份，重名会互相覆盖 —— 必须拦住。
    ElMessage.warning(`策略「${n}」已存在，换个名字`)
    return
  }
  try {
    await createPolicy(props.sop, {
      apiVersion: 2,
      name: n,
      tool: props.toolName,
      chinese_name: n,
      description: '',
      kind: newKind.value,
      script: draft.value,
      cases: [],
    })
    await reload()
    if (newKind.value !== 'danger' && !bound.value.includes(n)) {
      bound.value = [...bound.value, n]
    }
    creating.value = false
    selName.value = n
  } catch (e) {
    ElMessage.error(`创建失败：${e instanceof Error ? e.message : String(e)}`)
  }
}

/** 把脚本草稿写回后端。 */
async function applyScript(): Promise<void> {
  const n = selName.value
  const cur = n ? lib.value[n] : null
  if (!n || !cur) return
  try {
    await updatePolicy(props.sop, n, { ...cur, script: draft.value }, null)
    lib.value = { ...lib.value, [n]: { ...cur, script: draft.value } }
    ElMessage.success('已保存')
  } catch (e) {
    ElMessage.error(`保存失败：${e instanceof Error ? e.message : String(e)}`)
  }
}

async function remove(): Promise<void> {
  const n = selName.value
  if (!n) return
  if (!confirm(`删除策略「${n}」？所有引用它的场景都会失去这条策略。`)) return
  try {
    await deletePolicy(props.sop, n)
    const next = { ...lib.value }
    delete next[n]
    lib.value = next
    bound.value = bound.value.filter(x => x !== n)
    selName.value = null
    draft.value = ''
  } catch (e) {
    ElMessage.error(`删除失败：${e instanceof Error ? e.message : String(e)}`)
  }
}

/** 从链里摘掉（不删定义）。 */
function unlink(n: string): void {
  bound.value = bound.value.filter(x => x !== n)
}

/** 挂到链尾。 */
function link(n: string): void {
  if (bound.value.includes(n)) return
  bound.value = [...bound.value, n]
}

/** 上移 / 下移 —— 顺序就是执行顺序。 */
function move(n: string, delta: number): void {
  const i = bound.value.indexOf(n)
  const j = i + delta
  if (i < 0 || j < 0 || j >= bound.value.length) return
  const next = [...bound.value]
  const a = next[i]
  const b = next[j]
  if (a === undefined || b === undefined) return
  next[i] = b
  next[j] = a
  bound.value = next
}

/** 确定：把链交回父组件。 */
function confirmAll(): void {
  emit('save', bound.value)
  emit('close')
}
</script>

<template>
  <div class="sop-policy-panel">
    <div class="hd">
      <div class="hd-text">
        <h2>策略 · {{ props.toolName }}</h2>
        <p class="hd-sub">
          危险检测全局生效；黑名单 / 白名单按工具绑定。策略存在 <code>policies/</code> 里，用名字标识。
        </p>
      </div>
      <button type="button" class="btn" @click="emit('close')">收起</button>
    </div>

    <div class="body">
      <!-- 左栏：三个 tab + 候选列表 -->
      <div class="left">
        <div class="tabs">
          <button
            v-for="k in KINDS"
            :key="k"
            type="button"
            :class="['tab', { on: tab === k }]"
            @click="tab = k"
          >{{ KIND_LABEL[k] }}</button>
        </div>

        <p class="hint">{{ KIND_HINT[tab] }}</p>

        <div class="list">
          <div
            v-for="n in pool"
            :key="n"
            :class="['row', { on: selName === n }]"
            @click="pick(n)"
          >
            <span class="row-name">{{ n }}</span>
            <span v-if="bindable && isBound(n)" class="badge">已挂载</span>
          </div>
          <div v-if="pool.length === 0" class="empty">
            这个工具还没有{{ KIND_LABEL[tab] }}策略。
          </div>
        </div>

        <button type="button" class="add" @click="startCreate">＋ 新建{{ KIND_LABEL[tab] }}策略</button>

        <!-- 绑定顺序：只对黑/白名单有意义 -->
        <div v-if="bindable" class="chain">
          <div class="chain-hd">执行顺序 <small>{{ bound.length }} 条</small></div>
          <div v-for="(n, i) in bound" :key="n" class="chain-row">
            <span class="chain-idx">{{ i + 1 }}</span>
            <span class="chain-name" @click="pick(n)">{{ n }}</span>
            <button type="button" class="mini" title="上移" :disabled="i === 0" @click="move(n, -1)">↑</button>
            <button type="button" class="mini" title="下移" :disabled="i === bound.length - 1" @click="move(n, 1)">↓</button>
            <button type="button" class="mini" title="从链里摘掉（不删定义）" @click="unlink(n)">✕</button>
          </div>
          <div v-if="bound.length === 0" class="chain-empty">这个工具没挂任何策略。</div>
        </div>
      </div>

      <!-- 右栏：脚本 -->
      <div class="right">
        <template v-if="creating">
          <h4 class="rt">新建 · {{ KIND_LABEL[newKind] }}</h4>
          <input v-model="newName" class="ipt" placeholder="策略名（也是唯一标识，不能重复）" />
          <LuaEditor v-model="draft" />
          <div class="ops">
            <button type="button" class="btn primary" @click="createOne">＋ 创建</button>
            <button type="button" class="btn" @click="creating = false">取消</button>
          </div>
        </template>

        <template v-else-if="!sel">
          <div class="empty">左边选一个策略看脚本，或新建一个。</div>
        </template>

        <template v-else>
          <div class="rt-row">
            <strong class="rt">{{ selName }}</strong>
            <span class="kind-tag">{{ KIND_LABEL[(sel.kind as PolicyKind)] ?? sel.kind }}</span>
          </div>
          <LuaEditor v-model="draft" />
          <div class="ops">
            <button type="button" class="btn primary" @click="applyScript">写入草稿</button>
            <button
              v-if="bindable"
              type="button"
              class="btn"
              @click="isBound(selName!) ? unlink(selName!) : link(selName!)"
            >{{ isBound(selName!) ? '从链里摘掉' : '挂到这个工具' }}</button>
            <button type="button" class="btn danger" @click="remove">删除策略</button>
          </div>
        </template>
      </div>
    </div>

    <div class="ft">
      <span class="ft-hint">脚本改动即时落盘；绑定关系点「确定」生效</span>
      <div class="ft-ops">
        <button type="button" class="btn" @click="emit('close')">取消</button>
        <button type="button" class="btn primary" @click="confirmAll">确定</button>
      </div>
    </div>
  </div>
</template>

<style scoped>
.sop-policy-panel {
  display: flex;
  flex-direction: column;
  gap: 10px;
  border: 1px solid var(--ds-border);
  border-radius: var(--ds-r-md);
  background: var(--ds-surface);
  padding: 14px 16px;
  margin-top: 12px;
}
.hd {
  display: flex;
  align-items: flex-start;
  justify-content: space-between;
  gap: 12px;
}
.hd h2 {
  font-size: 1.05rem;
  margin: 0;
  color: var(--ds-text-strong);
}
.hd-sub {
  margin: 5px 0 0;
  font-size: 0.8rem;
  line-height: 1.6;
  color: var(--ds-text-dim);
}
.hd-sub code {
  font-family: var(--ds-font-mono);
}

.body {
  flex: 1;
  display: flex;
  gap: 20px;
  padding: 18px 0;
  min-height: 0;
  height: 60vh;
  overflow: hidden;
}

/* ── 左栏 ── */
.left {
  width: 42%;
  flex-shrink: 0;
  display: flex;
  flex-direction: column;
  gap: 10px;
  min-height: 0;
}
.tabs {
  display: flex;
  gap: 4px;
  padding: 3px;
  border: 1px solid var(--ds-border);
  border-radius: var(--ds-r-sm);
  background: var(--ds-surface-2);
}
.tab {
  flex: 1;
  padding: 6px 0;
  font-size: 0.8rem;
  font-family: inherit;
  color: var(--ds-text-dim);
  background: transparent;
  border: none;
  border-radius: calc(var(--ds-r-sm) - 2px);
  cursor: pointer;
}
.tab.on {
  background: var(--ds-primary);
  color: #fff;
}
.hint {
  margin: 0;
  font-size: 0.74rem;
  line-height: 1.6;
  color: var(--ds-text-dim);
}
.list {
  flex: 1;
  min-height: 80px;
  overflow-y: auto;
  display: flex;
  flex-direction: column;
  gap: 4px;
  border: 1px solid var(--ds-border);
  border-radius: var(--ds-r-sm);
  padding: 6px;
  background: var(--ds-surface);
}
.row {
  display: flex;
  align-items: center;
  gap: 8px;
  padding: 6px 8px;
  border-radius: var(--ds-r-sm);
  cursor: pointer;
  border: 1px solid transparent;
}
.row:hover {
  background: var(--ds-surface-2);
}
.row.on {
  border-color: var(--ds-primary);
  background: var(--ds-primary-bg);
}
.row-name {
  flex: 1;
  min-width: 0;
  font-size: 0.82rem;
  font-family: var(--ds-font-mono);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.badge {
  flex-shrink: 0;
  font-size: 0.68rem;
  padding: 1px 5px;
  border-radius: var(--ds-r-sm);
  color: var(--ds-success);
  border: 1px solid currentColor;
}
.add {
  padding: 7px 10px;
  border: 1px dashed var(--ds-border-strong);
  border-radius: var(--ds-r-sm);
  background: none;
  color: var(--ds-text-soft);
  font-size: 0.8rem;
  font-family: inherit;
  cursor: pointer;
}
.add:hover {
  border-color: var(--ds-primary);
  color: var(--ds-primary);
}

/* 绑定顺序 */
.chain {
  border: 1px solid var(--ds-border);
  border-radius: var(--ds-r-sm);
  background: var(--ds-surface);
  padding: 8px;
  max-height: 180px;
  overflow-y: auto;
}
.chain-hd {
  font-size: 0.74rem;
  font-weight: 600;
  color: var(--ds-text-dim);
  text-transform: uppercase;
  letter-spacing: 0.04em;
  margin-bottom: 6px;
}
.chain-hd small {
  font-weight: normal;
  text-transform: none;
  letter-spacing: 0;
  margin-left: 4px;
}
.chain-row {
  display: flex;
  align-items: center;
  gap: 4px;
  padding: 3px 0;
}
.chain-idx {
  width: 16px;
  flex-shrink: 0;
  font-size: 0.7rem;
  color: var(--ds-text-dim);
  text-align: right;
}
.chain-name {
  flex: 1;
  min-width: 0;
  font-size: 0.78rem;
  font-family: var(--ds-font-mono);
  cursor: pointer;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.chain-name:hover {
  color: var(--ds-primary);
}
.chain-empty {
  font-size: 0.76rem;
  color: var(--ds-text-dim);
}
.mini {
  border: 1px solid var(--ds-border);
  border-radius: var(--ds-r-sm);
  background: transparent;
  color: var(--ds-text-dim);
  font-size: 0.7rem;
  line-height: 1;
  padding: 2px 5px;
  cursor: pointer;
  flex-shrink: 0;
}
.mini:disabled {
  opacity: 0.3;
  cursor: not-allowed;
}

/* ── 右栏 ── */
.right {
  flex: 1;
  min-width: 0;
  display: flex;
  flex-direction: column;
  gap: 10px;
  overflow-y: auto;
}
.rt {
  margin: 0;
  font-size: 0.92rem;
  color: var(--ds-text-strong);
}
.rt-row {
  display: flex;
  align-items: center;
  gap: 8px;
}
.kind-tag {
  font-size: 0.7rem;
  padding: 2px 6px;
  border-radius: var(--ds-r-sm);
  border: 1px solid var(--ds-border-strong);
  color: var(--ds-text-dim);
}
.ipt {
  width: 100%;
  box-sizing: border-box;
  padding: 7px 10px;
  border: 1px solid var(--ds-border);
  border-radius: var(--ds-r-sm);
  background: var(--ds-surface-2);
  color: var(--ds-text);
  font-size: 0.85rem;
  font-family: inherit;
}
.ops {
  display: flex;
  gap: 8px;
  flex-wrap: wrap;
}
.empty {
  font-size: 0.8rem;
  color: var(--ds-text-dim);
}

/* ── 按钮 / 底栏 ── */
.btn {
  padding: 6px 12px;
  border: 1px solid var(--ds-border-strong);
  border-radius: var(--ds-r-sm);
  background: var(--ds-surface);
  color: var(--ds-text);
  font-size: 0.8rem;
  font-family: inherit;
  cursor: pointer;
}
.btn.primary {
  border-color: var(--ds-primary);
  background: var(--ds-primary);
  color: #fff;
}
.btn.danger {
  border-color: var(--ds-danger-border, var(--ds-danger));
  color: var(--ds-danger);
}
.ft {
  display: flex;
  align-items: center;
  justify-content: space-between;
  width: 100%;
}
.ft-hint {
  font-size: 0.76rem;
  color: var(--ds-text-dim);
}
.ft-ops {
  display: flex;
  gap: 8px;
}
</style>
