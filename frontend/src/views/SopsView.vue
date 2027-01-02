<script setup lang="ts">
/**
 * SOP 管理弹窗：左侧 SOP 列表，右侧分「SOP / 场景 / 工具 / 策略」四块。
 *
 * 没有全局包：每个 SOP 自己的场景、工具、策略都在这里管。
 * 由 `useSopManager().open(...)` 打开，`App.vue` 里挂一份。
 */
import { computed, ref, watch } from 'vue'
import { ElDialog, ElMessage, ElMessageBox } from 'element-plus'
import 'element-plus/es/components/dialog/style/css'
import { listSops, getSopDetail, putSop, putScene, deleteSop, type SceneSopMeta } from '@/api/sop'
import { fetchProviders, fetchTools } from '@/api/chat'
import { useChatSession } from '@/stores/session'
import { useSopManager } from '@/stores/sopManager'
import { listTools, listPolicies, type ToolItem, type PolicyItem } from '@/api/items'
import SopSceneEditor from '@/components/SopSceneEditor.vue'
import SopToolEditor from '@/components/SopToolEditor.vue'
import SopPolicyEditor from '@/components/SopPolicyEditor.vue'
import SopSettingsPanel from '@/views/sop/SopSettingsPanel.vue'

const mgr = useSopManager()
const session = useChatSession()
const sops = ref<SceneSopMeta[]>([])
const sopName = ref('')
const activeSop = computed(() => sops.value.find((s) => s.name === sopName.value) ?? null)
const tab = ref<'sop' | 'scenes' | 'tools' | 'policies'>('sop')
const tabOptions = [
  { label: 'SOP', value: 'sop' },
  { label: '场景', value: 'scenes' },
  { label: '工具', value: 'tools' },
  { label: '策略', value: 'policies' },
]
const tools = ref<ToolItem[]>([])
const policies = ref<PolicyItem[]>([])
const activeTool = ref<ToolItem | null>(null)
const activePolicy = ref<PolicyItem | null>(null)
const loading = ref(false)

/** 弹窗两个状态：list = SOP 列表；detail = 某个 SOP 的内容（tab / 场景 / 工具 / 策略）。 */
const view = ref<'list' | 'detail'>('list')

function openDetail(name: string, toTab?: 'sop' | 'scenes' | 'tools' | 'policies'): void {
  sopName.value = name
  mgr.scene = ''
  if (toTab) tab.value = toTab
  view.value = 'detail'
}

function backToList(): void {
  view.value = 'list'
}

async function loadSops(): Promise<void> {
  sops.value = await listSops()
  const qSop = mgr.sop
  if (qSop && sops.value.some((s) => s.name === qSop)) {
    sopName.value = qSop
    view.value = 'detail'
    return
  }
  if (!sops.value.some((s) => s.name === sopName.value)) {
    sopName.value = sops.value[0]?.name ?? ''
  }
}

async function loadItems(): Promise<void> {
  if (!sopName.value) {
    tools.value = []
    policies.value = []
    return
  }
  loading.value = true
  try {
    const [tl, pl] = await Promise.all([listTools(sopName.value), listPolicies(sopName.value)])
    tools.value = tl
    policies.value = pl
    if (activeTool.value && !tl.some((t) => t.name === activeTool.value!.name))
      activeTool.value = null
    if (activePolicy.value && !pl.some((p) => p.name === activePolicy.value!.name))
      activePolicy.value = null
    // 打开时指定了 `policy`（从场景策略面板跳来）：定位到那条策略
    const qp = mgr.policy
    if (qp) {
      const hit = pl.find((p) => p.name === qp)
      if (hit) activePolicy.value = hit
    }
  } finally {
    loading.value = false
  }
}

watch(sopName, () => {
  void loadItems()
})
watch(tab, () => {
  activeTool.value = null
  activePolicy.value = null
})

async function createSop(): Promise<void> {
  let name = ''
  try {
    const { value } = await ElMessageBox.prompt('SOP 名（目录名）', '新建 SOP', {
      inputPattern: /^[^/\\]+$/,
      inputErrorMessage: '不能为空，且不能包含 / 或 \\',
    })
    name = value.trim()
  } catch {
    return
  }
  const sceneName = 'start'
  try {
    await putSop(
      name,
      {
        apiVersion: 2,
        name,
        prompt: { layout: '你是助手' },
        meta_tools: false,
        enable_invoke: false,
        enable_request: false,
        entry_scene: sceneName,
      },
      null,
    )

    const entry = crypto.randomUUID()
    await putScene(
      name,
      sceneName,
      {
        apiVersion: 2,
        name: sceneName,
        title: null,
        persona: null,
        extends: [],
        remove: [],
        tools: {},
        policies: [],
        entry,
        steps: [{ id: entry, type: 'user_talk', title: '开始', config: {}, next: [] }],
      },
      null,
    )

    ElMessage.success(`已建 SOP \`${name}\`（含入口场景 start）`)
    await loadSops()
    sopName.value = name
  } catch (e) {
    ElMessage.error(`新建失败：${e instanceof Error ? e.message : String(e)}`)
  }
}

async function openSop(): Promise<void> {
  if (!sopName.value) return
  try {
    await getSopDetail(sopName.value)
  } catch {
    /* 详情只是兜底，失败不拦 */
  }
}

/** 删一个 SOP：确认 → 调接口 → 刷新列表。`s` 给名字串也行（弹窗那边只有名字）。 */
async function removeSop(s: SceneSopMeta | string): Promise<void> {
  const name = typeof s === 'string' ? s : s.name
  const title = typeof s === 'string' ? null : s.title
  try {
    await ElMessageBox.confirm(
      `删除 SOP「${title || name}」？目录 ${name}/ 下的场景、工具、策略会一起删掉，无法恢复。`,
      '删除 SOP',
      { type: 'warning', confirmButtonText: '删除', cancelButtonText: '取消' },
    )
  } catch {
    return
  }
  try {
    await deleteSop(name)
    ElMessage.success(`已删除 \`${name}\``)
    await loadSops()
    await loadItems()
  } catch (e) {
    ElMessage.error(`删除失败：${e instanceof Error ? e.message : String(e)}`)
  }
}

const KIND_LABELS: Record<PolicyItem['kind'], string> = {
  danger: '危险',
  blacklist: '黑名单',
  whitelist: '白名单',
}
/** 策略列表的 kind 筛选；空 = 全部。 */
const kindFilter = ref<PolicyItem['kind'] | ''>('')
const filteredPolicies = computed(() =>
  kindFilter.value ? policies.value.filter((p) => p.kind === kindFilter.value) : policies.value,
)

function newTool(): void {
  activeTool.value = null
}

async function onToolDeleted(): Promise<void> {
  activeTool.value = null
  await loadItems()
}

function newPolicy(): void {
  activePolicy.value = null
}

async function onPolicyDeleted(): Promise<void> {
  activePolicy.value = null
  await loadItems()
}

const roleDialog = ref<InstanceType<typeof SopSettingsPanel> | null>(null)

async function onSopSaved(savedName: string): Promise<void> {
  await loadSops()
  if (savedName) sopName.value = savedName
  await loadItems()
}

watch(
  () => mgr.visible,
  async (v) => {
    if (!v) return
    tab.value = mgr.tab
    // 从别处带参打开（指定 sop / policy / scene）才直接进详情，否则回列表
    view.value = mgr.sop || mgr.scene || mgr.policy ? 'detail' : 'list'
    if (!session.providers.length) {
      try {
        session.providers = await fetchProviders()
      } catch {
        /* 拿不到就空着 */
      }
    }
    if (!session.allTools.length) {
      try {
        session.allTools = await fetchTools()
      } catch {
        /* 拿不到就空着 */
      }
    }
    await loadSops()
    await loadItems()
  },
)
</script>

<template>
  <ElDialog
    v-model="mgr.visible"
    width="1100px"
    top="6vh"
    append-to-body
    destroy-on-close
  >
  <template #header>
    <div class="dialog-head">
      <template v-if="view === 'list'">
        <h3 class="list-title">SOP 管理</h3>
        <el-button size="small" type="primary" @click="createSop">＋ 新建</el-button>
      </template>
      <template v-else>
        <button type="button" class="back-btn" @click="backToList">←</button>
        <div class="detail-head__text">
          <strong class="detail-title">{{ activeSop?.title || sopName }}</strong>
          <span class="detail-sub">{{ sopName }}</span>
        </div>
          <el-segmented v-model="tab" size="small" :options="tabOptions" />
      </template>
    </div>
  </template>
  <div class="page">
    <!-- ── 状态一：SOP 列表 ── -->
    <template v-if="view === 'list'">
      <div class="list-view">
        <div class="sop-grid">
          <button
            v-for="s in sops"
            :key="s.name"
            type="button"
            class="sop-card"
            :class="{ 'sop-card--bad': s.errors.length > 0 }"
            @click="openDetail(s.name)"
          >
            <span class="sop-card__title">{{ s.title || s.name }}</span>
            <span v-if="s.errors.length" class="sop-card__tag">有问题</span>
            <span class="sop-card__sub">{{ s.name }}</span>
            <span class="sop-card__meta">{{ s.scene_count ?? 0 }} 个场景</span>
          </button>
          <div v-if="!sops.length" class="empty">还没有 SOP。</div>
        </div>
      </div>
    </template>

    <!-- ── 状态二：SOP 详情 ── -->
    <template v-else>
      <main class="sop-main">
      <div v-loading="loading" class="body">
        <div v-if="activeSop?.errors.length" class="err-box">
          <div class="err-title">这个 SOP 有问题：</div>
          <ul class="err-list">
            <li v-for="(e, i) in activeSop.errors" :key="i">{{ e }}</li>
          </ul>
        </div>

        <SopSettingsPanel
          v-if="tab === 'sop' && sopName"
          ref="roleDialog"
          :key="`sop-${sopName}`"
          :session-sop-name="sopName"
          @saved="onSopSaved"
          @deleted="s => removeSop(s)"
        />

        <SopSceneEditor
          v-if="tab === 'scenes' && sopName"
          :key="`scene-${sopName}`"
          :sop="sopName"
          :initial-scene="mgr.scene || null"
          @changed="loadItems"
        />

        <template v-else-if="tab === 'tools' && sopName">
          <div class="split">
            <div class="list">
              <el-button size="small" @click="newTool">＋ 新建工具</el-button>
              <div
                v-for="t in tools"
                :key="t.name"
                class="ds-item"
                :class="{ active: activeTool?.name === t.name }"
                @click="activeTool = t"
              >
                <span class="ds-item__name">{{ t.chinese_name || t.name }}</span>
                <span class="ds-item__sub">{{ t.name }}</span>
              </div>
            </div>
            <div class="detail">
              <SopToolEditor
                :key="`tool-${sopName}-${activeTool?.name ?? 'new'}`"
                :sop="sopName"
                :item="activeTool"
                @saved="loadItems"
                @deleted="onToolDeleted"
              />
            </div>
          </div>
        </template>

        <template v-else-if="tab === 'policies' && sopName">
          <div class="split">
            <div class="list">
              <el-button size="small" @click="newPolicy">＋ 新建策略</el-button>
              <el-radio-group v-model="kindFilter" size="small" class="kind-filter">
                <el-radio-button value="">全部</el-radio-button>
                <el-radio-button value="danger">{{ KIND_LABELS.danger }}</el-radio-button>
                <el-radio-button value="blacklist">{{ KIND_LABELS.blacklist }}</el-radio-button>
                <el-radio-button value="whitelist">{{ KIND_LABELS.whitelist }}</el-radio-button>
              </el-radio-group>
              <div
                v-for="p in filteredPolicies"
                :key="p.name"
                class="ds-item"
                :class="{ active: activePolicy?.name === p.name }"
                @click="activePolicy = p"
              >
                <span class="ds-item__name">{{ p.chinese_name || p.name }}</span>
                <span class="ds-item__sub">{{ p.name }} · {{ p.tool }}</span>
              </div>
            </div>
            <div class="detail">
              <SopPolicyEditor
                :key="`policy-${sopName}-${activePolicy?.name ?? 'new'}`"
                :sop="sopName"
                :item="activePolicy"
                :tools="tools"
                @saved="loadItems"
                @deleted="onPolicyDeleted"
              />
            </div>
          </div>
        </template>
      </div>
    </main>
    </template>
  </div>
  </ElDialog>
</template>

<style scoped>
/* 弹窗外壳：两态共用一个 flex 容器 */
.page {
  display: flex;
  height: 100%;
  gap: 16px;
  padding: 0;
  box-sizing: border-box;
  min-height: 420px;
  max-height: 68vh;
}
/* ── 状态一：SOP 列表 ── */
.list-view {
  flex: 1;
  min-width: 0;
  display: flex;
  flex-direction: column;
  gap: 14px;
}
.list-title {
  margin: 0;
  font-size: 0.95rem;
  font-weight: 600;
  color: var(--ds-text-strong);
}
/* 卡片网格：2 列，自动撑满，滚动交给容器 */
.sop-grid {
  flex: 1;
  min-height: 0;
  overflow-y: auto;
  display: grid;
  grid-template-columns: repeat(auto-fill, minmax(230px, 1fr));
  gap: 10px;
  align-content: start;
  padding: 2px;
}
.sop-card {
  display: flex;
  flex-direction: column;
  align-items: flex-start;
  gap: 4px;
  padding: 12px 14px;
  border: 1px solid var(--ds-border);
  border-radius: var(--ds-r-md);
  background: var(--ds-surface-2);
  color: var(--ds-text);
  font-family: inherit;
  text-align: left;
  cursor: pointer;
  transition: border-color 0.15s, background 0.15s, transform 0.15s;
}
.sop-card:hover {
  border-color: var(--ds-primary-border);
  background: var(--ds-surface-3);
  transform: translateY(-1px);
}
.sop-card--bad {
  border-color: var(--ds-danger-border-soft);
}
.sop-card__title {
  font-size: 0.9rem;
  font-weight: 600;
  color: var(--ds-text-strong);
  max-width: 100%;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.sop-card__tag {
  padding: 1px 6px;
  border-radius: var(--ds-r-full);
  background: var(--ds-danger-bg);
  color: var(--ds-danger);
  font-size: 0.68rem;
}
.sop-card__sub {
  font-size: 0.72rem;
  color: var(--ds-text-dim);
  font-family: var(--ds-font-mono);
  max-width: 100%;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.sop-card__meta {
  font-size: 0.72rem;
  color: var(--ds-text-soft);
}

/* 弹窗标题栏：两态共用，列表态是标题+新建，详情态是返回+当前 SOP */
.dialog-head {
  display: flex;
  align-items: center;
  gap: 10px;
  min-width: 0;
}
.detail-head__text {
  display: flex;
  flex-direction: column;
  min-width: 0;
  line-height: 1.3;
}
.detail-title {
  font-size: 0.95rem;
  color: var(--ds-text-strong);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.detail-sub {
  font-size: 0.7rem;
  color: var(--ds-text-dim);
  font-family: var(--ds-font-mono);
}
.back-btn {
  flex: none;
  width: 28px;
  height: 28px;
  display: flex;
  align-items: center;
  justify-content: center;
  border: 1px solid var(--ds-border);
  border-radius: var(--ds-r-sm);
  background: transparent;
  color: var(--ds-text-soft);
  font-size: 0.85rem;
  cursor: pointer;
  transition: color 0.15s, border-color 0.15s;
}
.back-btn:hover {
  color: var(--ds-primary);
  border-color: var(--ds-primary-border);
}

.body {
  flex: 1;
  min-height: 0;
}

/* 详情头部 + 内容区 */
.sop-main {
  flex: 1;
  min-width: 0;
  overflow: auto;
  display: flex;
  flex-direction: column;
  gap: 10px;
}

/* 错误提示 */
.err-box {
  margin-bottom: 10px;
  padding: 8px 12px;
  border: 1px solid var(--ds-danger, #e5484d);
  border-radius: var(--ds-r-sm, 6px);
  background: var(--ds-danger-bg, #fdecec);
  color: var(--ds-danger, #e5484d);
  font-size: 0.8rem;
}
.err-title {
  font-weight: 600;
  margin-bottom: 4px;
}
.err-list {
  margin: 0;
  padding-left: 18px;
  line-height: 1.5;
}

/* 工具 / 策略 tab 的左右分栏 */
.split {
  display: flex;
  gap: 16px;
  height: 100%;
}
.list {
  width: 220px;
  flex: none;
  display: flex;
  flex-direction: column;
  gap: 4px;
  overflow-y: auto;
}
.kind-filter {
  flex-wrap: wrap;
}
.detail {
  flex: 1;
  min-width: 0;
  overflow: auto;
}

/* 空态 */
.empty {
  color: var(--ds-text-dim, #999);
  font-size: 0.85rem;
  padding: 16px;
  text-align: center;
}
</style>

