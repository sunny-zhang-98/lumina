<script setup lang="ts">
/**
 * SOP 管理页：左侧 SOP 列表，右侧分「场景 / 工具 / 策略」三块。
 *
 * 没有全局包：每个 SOP 自己的场景、工具、策略都在这里管。
 */
import { computed, onMounted, ref, watch } from 'vue'
import { useRoute } from 'vue-router'
import { ElMessage, ElMessageBox } from 'element-plus'
import { listSops, getSopDetail, putSop, putScene, deleteSop, type SceneSopMeta } from '@/api/sop'
import { fetchProviders, fetchTools } from '@/api/chat'
import { useChatSession } from '@/stores/session'
import { listTools, listPolicies, type ToolItem, type PolicyItem } from '@/api/items'
import SopSceneEditor from '@/components/SopSceneEditor.vue'
import SopToolEditor from '@/components/SopToolEditor.vue'
import SopPolicyEditor from '@/components/SopPolicyEditor.vue'
import SopSettingsPanel from '@/views/sop/SopSettingsPanel.vue'

const route = useRoute()
const session = useChatSession()
const sops = ref<SceneSopMeta[]>([])
const sopName = ref('')
const activeSop = computed(() => sops.value.find((s) => s.name === sopName.value) ?? null)
const tab = ref<'sop' | 'scenes' | 'tools' | 'policies'>('sop')
const tools = ref<ToolItem[]>([])
const policies = ref<PolicyItem[]>([])
const activeTool = ref<ToolItem | null>(null)
const activePolicy = ref<PolicyItem | null>(null)
const loading = ref(false)

async function loadSops(): Promise<void> {
  sops.value = await listSops()
  const qSop = typeof route.query.sop === 'string' ? route.query.sop : ''
  if (qSop && sops.value.some((s) => s.name === qSop)) {
    sopName.value = qSop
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

async function removeSop(s: SceneSopMeta): Promise<void> {
  try {
    await ElMessageBox.confirm(
      `删除 SOP「${s.title || s.name}」？目录 ${s.name}/ 下的场景、工具、策略会一起删掉，无法恢复。`,
      '删除 SOP',
      { type: 'warning', confirmButtonText: '删除', cancelButtonText: '取消' },
    )
  } catch {
    return
  }
  try {
    await deleteSop(s.name)
    ElMessage.success(`已删除 \`${s.name}\``)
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

onMounted(async () => {
  const qTab = route.query.tab
  if (qTab === 'sop' || qTab === 'scenes' || qTab === 'tools' || qTab === 'policies')
    tab.value = qTab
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
})
</script>

<template>
  <div class="page">
    <aside class="sidebar">
      <div class="side-head">
        <span>SOP</span>
        <el-button size="small" type="primary" @click="createSop">＋ 新建</el-button>
      </div>
      <div class="sop-list">
        <div
          v-for="s in sops"
          :key="s.name"
          class="sop-item"
          :class="{ active: s.name === sopName, bad: s.errors.length > 0 }"
          @click="sopName = s.name"
        >
          <div class="sop-name">
            <span class="sop-title">{{ s.title || s.name }}</span>
            <el-tag v-if="s.errors.length" size="small" type="danger" effect="plain">有问题</el-tag>
            <el-button
              class="sop-del"
              size="small"
              link
              type="danger"
              title="删除"
              @click.stop="removeSop(s)"
              >删</el-button
            >
          </div>
          <div class="sop-sub">{{ s.name }} · {{ s.scene_count ?? 0 }} 个场景</div>
        </div>
        <div v-if="!sops.length" class="empty">还没有 SOP。</div>
      </div>
    </aside>

    <main class="main">
      <div class="tabs">
        <el-radio-group v-model="tab" size="small">
          <el-radio-button value="sop">SOP</el-radio-button>
          <el-radio-button value="scenes">场景</el-radio-button>
          <el-radio-button value="tools">工具</el-radio-button>
          <el-radio-button value="policies">策略</el-radio-button>
        </el-radio-group>
      </div>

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
        />

        <SopSceneEditor
          v-if="tab === 'scenes' && sopName"
          :key="`scene-${sopName}`"
          :sop="sopName"
          @changed="loadItems"
        />

        <template v-else-if="tab === 'tools' && sopName">
          <div class="split">
            <div class="list">
              <el-button size="small" @click="newTool">＋ 新建工具</el-button>
              <div
                v-for="t in tools"
                :key="t.name"
                class="row-item"
                :class="{ active: activeTool?.name === t.name }"
                @click="activeTool = t"
              >
                <span class="r-name">{{ t.chinese_name || t.name }}</span>
                <span class="r-sub">{{ t.name }}</span>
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
                class="row-item"
                :class="{ active: activePolicy?.name === p.name }"
                @click="activePolicy = p"
              >
                <span class="r-name">{{ p.chinese_name || p.name }}</span>
                <span class="r-sub">{{ p.name }} · {{ p.tool }}</span>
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
  </div>
</template>

<style scoped>
.page {
  display: flex;
  height: 100%;
  gap: 16px;
  padding: 16px;
  box-sizing: border-box;
}
.sidebar {
  width: 240px;
  flex: none;
  display: flex;
  flex-direction: column;
  gap: 10px;
}
.side-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  font-weight: 600;
}
.sop-list {
  flex: 1;
  min-height: 0;
  overflow-y: auto;
  display: flex;
  flex-direction: column;
  gap: 4px;
}
.sop-item {
  padding: 8px 10px;
  border-radius: var(--ds-r-sm, 6px);
  cursor: pointer;
  border: 1px solid transparent;
}
.sop-item:hover {
  background: var(--ds-hover, #f5f5f5);
}
.sop-item.active {
  border-color: var(--ds-primary, #4f8cff);
  background: var(--ds-primary-bg, #e8f0fe);
}
.sop-item.bad {
  border-color: var(--ds-danger, #e5484d);
}
.sop-name {
  font-size: 0.9rem;
  display: flex;
  align-items: center;
  gap: 6px;
}
.sop-title {
  flex: 1;
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.sop-del {
  flex: none;
  padding: 0;
}
.sop-sub {
  font-size: 0.72rem;
  color: var(--ds-text-dim, #999);
}
.main {
  flex: 1;
  min-width: 0;
  overflow: auto;
  display: flex;
  flex-direction: column;
  gap: 10px;
}
.tabs {
  flex: none;
}
.body {
  flex: 1;
  min-height: 0;
}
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
.row-item {
  display: flex;
  flex-direction: column;
  padding: 6px 8px;
  border-radius: var(--ds-r-sm);
  cursor: pointer;
  border: 1px solid transparent;
}
.row-item:hover {
  background: var(--ds-hover, #f5f5f5);
}
.kind-filter {
  flex-wrap: wrap;
}
.row-item.active {
  border-color: var(--ds-primary, #4f8cff);
  background: var(--ds-primary-bg, #e8f0fe);
}
.r-name {
  font-size: 0.85rem;
}
.r-sub {
  font-size: 0.7rem;
  color: var(--ds-text-dim, #999);
  font-family: var(--ds-font-mono);
}
.detail {
  flex: 1;
  min-width: 0;
  overflow: auto;
}
.empty {
  color: var(--ds-text-dim, #999);
  font-size: 0.85rem;
  padding: 16px;
  text-align: center;
}
</style>
