<script setup lang="ts">
/**
 * 场景策略面板：**一张表看本 SOP 的所有策略**（不用先选工具）。
 *
 * 语义像防火墙规则表：列出所有策略 + 所属工具 + 类型（danger / blacklist / whitelist），
 * 可按工具 / 类型 / 关键字筛选，勾选即挂到「当前场景」。
 *
 * 这里只做「看 + 勾」。策略的脚本、新建、删除都在策略管理页（`/sops?tab=policies`），
 * 点某一行会**新开页面**跳过去并定位到那条策略，本面板的勾选状态不受影响。
 *
 * 绑定落点（与后端 `agent/scene_config.rs` 一致）：
 * - danger：全局生效，**场景不能引用** → 只读，勾选置灰。
 * - 其它：策略 `tool` 是场景里已选工具 → 写进 `spec.tools[tool].policies`；
 *   工具没选 → 写进 `spec.policies`（场景级引用）。
 */
import { computed, ref, watch } from 'vue'
import { ElMessage } from 'element-plus'
import { useRouter } from 'vue-router'
import { listPolicies, type PolicyItem, type PolicyKind } from '@/api/items'

const KINDS: PolicyKind[] = ['danger', 'blacklist', 'whitelist']
const KIND_LABEL: Record<PolicyKind, string> = {
  danger: '危险检测',
  blacklist: '黑名单',
  whitelist: '白名单',
}
/** kind → ds-tag 配色：danger 红、blacklist 橙、whitelist 绿。 */
const KIND_TONE: Record<PolicyKind, string> = {
  danger: 'danger',
  blacklist: 'warn',
  whitelist: 'success',
}

const props = defineProps<{
  /** 所属 SOP。 */
  sop: string
  /** 已挂载的策略**名**（全部，含场景级与工具级）。 */
  boundNames: string[]
  /** 当前场景已选的工具名（用于判定「工具级 / 场景级」）。 */
  sceneTools: string[]
}>()

const emit = defineEmits<{
  close: []
  save: [names: string[]]
}>()

const router = useRouter()

/** 策略库。 */
const lib = ref<PolicyItem[]>([])
/** 已挂载（含顺序）。 */
const bound = ref<string[]>([])

/** 筛选。 */
const filterTool = ref<string>('')
const filterKind = ref<PolicyKind | ''>('')
const keyword = ref('')
/** 只看生效的规则：已勾选的 + danger（全局生效）。 */
const onlyEffective = ref(false)

async function reload(): Promise<void> {
  try {
    lib.value = await listPolicies(props.sop)
  } catch (e) {
    ElMessage.error(`加载策略失败：${e instanceof Error ? e.message : String(e)}`)
  }
}

watch(
  () => props.sop,
  () => {
    lib.value = []
    bound.value = [...props.boundNames]
    filterTool.value = ''
    filterKind.value = ''
    keyword.value = ''
    onlyEffective.value = false
    void reload()
  },
  { immediate: true },
)

/** 库里出现过的工具名（筛选用）。 */
const toolOptions = computed(() => {
  const s = new Set<string>()
  for (const p of lib.value) if (p.tool) s.add(p.tool)
  for (const t of props.sceneTools) s.add(t)
  return [...s].sort((a, b) => a.localeCompare(b))
})

/** 过滤后的列表。 */
const rows = computed(() => {
  const kw = keyword.value.trim().toLowerCase()
  return lib.value
    .filter((p) => {
      if (filterTool.value && p.tool !== filterTool.value) return false
      if (filterKind.value && p.kind !== filterKind.value) return false
      if (onlyEffective.value && p.kind !== 'danger' && !bound.value.includes(p.name)) return false
      if (kw && !p.name.toLowerCase().includes(kw) && !p.tool.toLowerCase().includes(kw)) {
        return false
      }
      return true
    })
    .slice()
    .sort((a, b) => a.tool.localeCompare(b.tool) || a.name.localeCompare(b.name))
})

function isBound(n: string): boolean {
  return bound.value.includes(n)
}

/** danger 全局生效，场景不能引用。 */
function bindable(p: PolicyItem): boolean {
  return p.kind !== 'danger'
}

/** 挂载落点文案。 */
function targetOf(p: PolicyItem): string {
  return props.sceneTools.includes(p.tool) ? `工具 ${p.tool}` : '场景级'
}

function toggle(p: PolicyItem): void {
  if (!bindable(p)) return
  if (isBound(p.name)) {
    bound.value = bound.value.filter((x) => x !== p.name)
  } else {
    bound.value = [...bound.value, p.name]
  }
}

/** 新开页面：策略管理页 → 策略 tab → 定位这条策略。 */
function openPolicy(p: PolicyItem): void {
  const href = router.resolve({
    path: '/sops',
    query: { sop: props.sop, tab: 'policies', policy: p.name },
  }).href
  window.open(href, '_blank', 'noopener')
}

/**
 * 确定：把已挂的策略交回父组件。
 *
 * 没有顺序 UI —— 输出顺序 = 当前列表顺序（工具名 → 策略名），
 * 这样勾选结果与看到的一致，不依赖点击先后。
 */
function confirmAll(): void {
  const order = new Map(rows.value.map((p, i) => [p.name, i]))
  emit(
    'save',
    bound.value.slice().sort((a, b) => (order.get(a) ?? 1e9) - (order.get(b) ?? 1e9)),
  )
  emit('close')
}
</script>

<template>
  <div class="sop-policy-panel">
    <div class="hd">
      <div class="hd-text">
        <h2>策略（全部 {{ lib.length }} 条，已挂 {{ bound.length }} 条）</h2>
        <p class="hd-sub">
          危险检测全局生效（场景不能引用）；黑名单 / 白名单可挂到当前场景。点策略名新开页面去编辑。
        </p>
      </div>
      <button type="button" class="ds-btn ds-btn--sm" @click="emit('close')">收起</button>
    </div>

    <div class="filter">
      <select v-model="filterTool" class="ipt sel">
        <option value="">全部工具</option>
        <option v-for="t in toolOptions" :key="t" :value="t">{{ t }}</option>
      </select>
      <select v-model="filterKind" class="ipt sel">
        <option value="">全部类型</option>
        <option v-for="k in KINDS" :key="k" :value="k">{{ KIND_LABEL[k] }}</option>
      </select>
      <input v-model="keyword" class="ipt" placeholder="搜索策略名 / 工具" />
      <label class="eff" :title="'已勾选的 + danger（全局生效）'">
        <input v-model="onlyEffective" type="checkbox" />
        只看生效
      </label>
    </div>

    <div class="body">
      <div class="list">
        <div v-for="p in rows" :key="p.name" class="row">
          <input
            type="checkbox"
            class="ck"
            :checked="isBound(p.name)"
            :disabled="!bindable(p)"
            :title="bindable(p) ? '挂到当前场景' : 'danger 全局生效，场景不能引用'"
            @click.stop="toggle(p)"
          />
          <button type="button" class="row-name" @click="openPolicy(p)">{{ p.name }}</button>
          <span class="ds-tag" :class="`ds-tag--${KIND_TONE[p.kind]}`">{{
            KIND_LABEL[p.kind]
          }}</span>
          <span class="row-tool">{{ p.tool }}</span>
          <button v-if="bindable(p)" type="button" class="lvl" @click="openPolicy(p)">
            {{ isBound(p.name) ? targetOf(p) : '编辑' }}
          </button>
        </div>
        <div v-if="rows.length === 0" class="empty">没有匹配的策略。</div>
      </div>
    </div>

    <div class="ft">
      <span class="ft-hint">挂载关系点「确定」生效</span>
      <div class="ft-ops">
        <button type="button" class="ds-btn ds-btn--sm" @click="emit('close')">取消</button>
        <button type="button" class="ds-btn ds-btn--primary ds-btn--sm" @click="confirmAll">确定</button>
      </div>
    </div>
  </div>
</template>

<style scoped>
.sop-policy-panel {
  display: flex;
  flex-direction: column;
  gap: 10px;
  padding: 4px 0;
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
.filter {
  display: flex;
  gap: 8px;
  align-items: center;
  flex-wrap: wrap;
}
.ipt {
  box-sizing: border-box;
  padding: 6px 9px;
  border: 1px solid var(--ds-border);
  border-radius: var(--ds-r-sm);
  background: var(--ds-surface-2);
  color: var(--ds-text);
  font-size: 0.82rem;
  font-family: inherit;
  flex: 1;
  min-width: 0;
}
.ipt.sel {
  flex: none;
  max-width: 220px;
}
.eff {
  flex: none;
  display: flex;
  align-items: center;
  gap: 4px;
  font-size: 0.78rem;
  color: var(--ds-text-dim);
  cursor: pointer;
  user-select: none;
}
.body {
  display: flex;
  gap: 16px;
  min-height: 0;
}
.list {
  flex: 1;
  min-width: 0;
  min-height: 120px;
  max-height: 52vh;
  overflow-y: auto;
  display: flex;
  flex-direction: column;
  gap: 4px;
}
.row {
  display: flex;
  align-items: center;
  gap: 8px;
  padding: 5px 8px;
  border-radius: var(--ds-r-sm);
}
.row:hover {
  background: var(--ds-surface-2);
}
.ck {
  flex: none;
}
.row-name {
  flex: 1;
  min-width: 0;
  padding: 0;
  border: none;
  background: none;
  text-align: left;
  font-size: 0.82rem;
  font-family: var(--ds-font-mono);
  color: var(--ds-text);
  cursor: pointer;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.row-name:hover {
  color: var(--ds-primary);
  text-decoration: underline;
}
.row-tool {
  flex: none;
  max-width: 160px;
  font-size: 0.72rem;
  font-family: var(--ds-font-mono);
  color: var(--ds-text-dim);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.lvl {
  flex: none;
  font-size: 0.68rem;
  padding: 1px 5px;
  border-radius: var(--ds-r-sm);
  border: 1px solid var(--ds-primary);
  background: none;
  color: var(--ds-primary);
  font-family: inherit;
  cursor: pointer;
}
.empty {
  font-size: 0.8rem;
  color: var(--ds-text-dim);
}
.ft {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
  border-top: 1px solid var(--ds-border);
  padding-top: 10px;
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
