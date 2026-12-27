<script setup lang="ts">
/**
 * 场景能力编辑：工具引用 + 策略引用 + extends / remove。
 *
 * 场景就是包 —— 直接选本 SOP 的工具和策略，并可继承其他场景。
 * 节点 / 出口仍走 SceneNodesDialog，这里不管图。
 */
import { computed, ref, watch } from 'vue'
import { ElMessage, ElMessageBox } from 'element-plus'
import {
  listScenes,
  listSops,
  getScene,
  putScene,
  deleteScene,
  type SceneMeta,
  type SceneSpec,
} from '@/api/sop'
import { listTools, listPolicies, type ToolItem, type PolicyItem } from '@/api/items'
import SceneNodesDialog from '@/components/flow/SceneNodesDialog.vue'
import SopPolicyDialog from '@/components/policy/SopPolicyDialog.vue'
import ToolPickerModal from '@/components/ToolPickerModal.vue'

const props = defineProps<{ sop: string }>()
const emit = defineEmits<{ changed: [] }>()

const scenes = ref<SceneMeta[]>([])
const sceneName = ref('')
const spec = ref<SceneSpec | null>(null)
const tools = ref<ToolItem[]>([])
const policies = ref<PolicyItem[]>([])
const loading = ref(false)
const nodesDialog = ref(false)
const toolPicker = ref(false)

/** 当前正在配置策略的工具（空 = 没选）。 */
const policyTool = ref('')

function openPolicy(tool: string): void {
  policyTool.value = policyTool.value === tool ? '' : tool
}

function onPolicySave(names: string[]): void {
  if (spec.value && policyTool.value) {
    const g = spec.value.tools[policyTool.value]
    if (g) g.policies = names
  }
}

async function loadAll(): Promise<void> {
  if (!props.sop) return
  loading.value = true
  try {
    const [sc, tl, pl] = await Promise.all([
      listScenes(props.sop),
      listTools(props.sop),
      listPolicies(props.sop),
    ])
    scenes.value = sc
    tools.value = tl
    policies.value = pl
    if (!scenes.value.some((s) => s.name === sceneName.value)) {
      sceneName.value = scenes.value.find((s) => s.is_entry)?.name ?? scenes.value[0]?.name ?? ''
    }
    await loadScene()
  } finally {
    loading.value = false
  }
}

async function loadScene(): Promise<void> {
  if (!props.sop || !sceneName.value) {
    spec.value = null
    return
  }
  spec.value = await getScene(props.sop, sceneName.value)
}

watch(
  () => props.sop,
  () => {
    void loadAll()
  },
  { immediate: true },
)
watch(sceneName, () => {
  void loadScene()
})

const toolNames = computed(() => tools.value.map((t) => t.name))
const policyNames = computed(() => policies.value.map((p) => p.name))

const otherScenes = computed(() =>
  scenes.value.filter((s) => s.name !== sceneName.value).map((s) => s.name),
)

/** 当前场景引用的工具名列表（用于多选绑定）。 */
const selectedTools = computed<string[]>({
  get: () => Object.keys(spec.value?.tools ?? {}),
  set: (names) => {
    if (!spec.value) return
    const cur = spec.value.tools
    const next: Record<string, { auto_run: boolean; policies: string[] }> = {}
    for (const n of names) {
      next[n] = cur[n] ?? { auto_run: false, policies: [] }
    }
    spec.value.tools = next
  },
})

function policiesOfTool(name: string): string[] {
  return spec.value?.tools[name]?.policies ?? []
}

function addTool(name: string): void {
  if (!spec.value) return
  if (spec.value.tools[name]) return
  spec.value.tools[name] = { auto_run: false, policies: [] }
}

function removeTool(name: string): void {
  if (!spec.value) return
  delete spec.value.tools[name]
}

function setPoliciesOfTool(name: string, list: string[]): void {
  const g = spec.value?.tools[name]
  if (g) g.policies = list
}

function setAutoRun(name: string, v: boolean): void {
  const g = spec.value?.tools[name]
  if (g) g.auto_run = v
}

async function removeScene(name: string): Promise<void> {
  if (!props.sop) return
  try {
    await ElMessageBox.confirm(`删除场景「${name}」？删除后无法恢复。`, '删除场景', {
      type: 'warning',
      confirmButtonText: '删除',
      cancelButtonText: '取消',
    })
  } catch {
    return
  }
  try {
    await deleteScene(props.sop, name)
    ElMessage.success(`已删除 ${name}`)
    const wasCur = sceneName.value === name
    emit('changed')
    await loadAll()
    if (wasCur) await loadScene()
  } catch (e) {
    ElMessage.error(`删除失败：${e instanceof Error ? e.message : String(e)}`)
  }
}

async function save(): Promise<void> {
  if (!props.sop || !sceneName.value || !spec.value) return
  try {
    await putScene(props.sop, sceneName.value, spec.value, null)
    ElMessage.success('已保存')
    emit('changed')
    await loadAll()
  } catch (e) {
    ElMessage.error(`保存失败：${e instanceof Error ? e.message : String(e)}`)
  }
}
</script>

<template>
  <div class="editor">
    <div class="split">
      <aside class="scene-side">
        <div class="side-head">
          <span>场景</span>
          <el-button size="small" @click="nodesDialog = true">节点清单…</el-button>
        </div>
        <div class="scene-list">
          <div
            v-for="s in scenes"
            :key="s.name"
            class="scene-item"
            :class="{ active: s.name === sceneName }"
            @click="sceneName = s.name"
          >
            <span class="scene-title">{{ s.title || s.name }}</span>
            <span v-if="s.is_entry" class="scene-entry">入口</span>
            <el-button
              class="scene-del"
              size="small"
              link
              type="danger"
              title="删除"
              @click.stop="removeScene(s.name)"
              >删</el-button
            >
          </div>
          <div v-if="!scenes.length" class="empty">还没有场景。</div>
        </div>
      </aside>

      <div class="main">
        <div class="head">
          <strong class="cur-scene">{{ sceneName }}</strong>
          <el-button type="primary" @click="save">保存</el-button>
        </div>

        <div v-if="loading" class="empty">加载中…</div>
        <div v-else-if="!spec" class="empty">这个 SOP 还没有场景。</div>
        <template v-else>
          <div class="row">
            <span class="lbl">继承场景</span>
            <el-select
              v-model="spec.extends"
              multiple
              filterable
              placeholder="可选择继承其他场景"
              class="grow"
            >
              <el-option v-for="n in otherScenes" :key="n" :label="n" :value="n" />
            </el-select>
          </div>
          <div class="row">
            <span class="lbl">remove</span>
            <el-select
              v-model="spec.remove"
              multiple
              filterable
              placeholder="删掉继承来的工具/策略名"
              class="grow"
            >
              <el-option
                v-for="n in [...toolNames, ...policyNames]"
                :key="n"
                :label="n"
                :value="n"
              />
            </el-select>
          </div>

          <div class="sec-title">工具（{{ selectedTools.length }}）</div>
          <div class="tool-pick-bar">
            <el-button size="small" type="primary" @click="toolPicker = true">＋ 选工具</el-button>
            <span class="tool-pick-hint">从系统工具和插件里选</span>
          </div>

          <div v-if="selectedTools.length" class="tool-list">
            <div v-for="n in selectedTools" :key="n" class="tool-row">
              <span class="tool-name">{{ n }}</span>
              <el-checkbox
                :model-value="spec.tools[n]?.auto_run ?? false"
                @update:model-value="(v: unknown) => setAutoRun(n, Boolean(v))"
                >自动运行</el-checkbox
              >
              <span class="bound">{{ policiesOfTool(n).length }} 条策略</span>
              <el-button size="small" @click="openPolicy(n)">配置策略…</el-button>
              <el-button size="small" link type="danger" @click="removeTool(n)">移除</el-button>
            </div>
          </div>

          <ToolPickerModal v-model:visible="toolPicker" :existing="selectedTools" @pick="addTool" />

          <SopPolicyDialog
            v-if="policyTool"
            :sop="props.sop"
            :tool-name="policyTool"
            :bound-names="policiesOfTool(policyTool)"
            @save="onPolicySave"
            @changed="loadAll"
            @close="policyTool = ''"
          />

          <div class="sec-title">直接引用的策略（{{ spec.policies.length }}）</div>
          <el-select v-model="spec.policies" multiple filterable class="grow">
            <el-option
              v-for="p in policies"
              :key="p.name"
              :label="`${p.name}（${p.chinese_name || p.kind}）`"
              :value="p.name"
            />
          </el-select>
        </template>
      </div>
    </div>

    <SceneNodesDialog v-model="nodesDialog" :sop-name="props.sop" :current-scene="sceneName" />
  </div>
</template>

<style scoped>
.editor {
  height: 100%;
}
.split {
  display: flex;
  gap: 16px;
  height: 100%;
}
.scene-side {
  width: 200px;
  flex: none;
  display: flex;
  flex-direction: column;
  gap: 8px;
}
.side-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  font-size: 12px;
  color: var(--ds-text-dim);
}
.scene-list {
  flex: 1;
  min-height: 0;
  overflow-y: auto;
  display: flex;
  flex-direction: column;
  gap: 4px;
}
.scene-item {
  display: flex;
  align-items: center;
  gap: 6px;
  padding: 6px 8px;
  border-radius: var(--ds-r-sm);
  cursor: pointer;
  border: 1px solid transparent;
}
.scene-item:hover {
  background: var(--ds-hover, #f5f5f5);
}
.scene-item.active {
  border-color: var(--ds-primary, #4f8cff);
  background: var(--ds-primary-bg, #e8f0fe);
}
.scene-title {
  flex: 1;
  min-width: 0;
  font-size: 0.85rem;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.scene-entry {
  flex: none;
  font-size: 0.68rem;
  color: var(--ds-primary);
}
.scene-del {
  flex: none;
  padding: 0;
}
.main {
  flex: 1;
  min-width: 0;
  display: flex;
  flex-direction: column;
  gap: 10px;
  overflow: auto;
}
.head {
  display: flex;
  gap: 8px;
  align-items: center;
}
.cur-scene {
  font-family: var(--ds-font-mono);
  font-size: 0.85rem;
}
.row {
  display: flex;
  align-items: center;
  gap: 8px;
}
.lbl {
  font-size: 12px;
  color: var(--ds-text-dim);
  width: 70px;
  flex: none;
}
.grow {
  flex: 1;
  min-width: 0;
}
.sec-title {
  font-size: 12px;
  color: var(--ds-text-dim);
  margin-top: 6px;
}
.tool-list {
  display: flex;
  flex-direction: column;
  gap: 6px;
}
.tool-pick-bar {
  display: flex;
  align-items: center;
  gap: 8px;
}
.tool-pick-hint {
  font-size: 12px;
  color: var(--ds-text-dim);
}
.tool-row {
  display: flex;
  align-items: center;
  gap: 8px;
}
.tool-name {
  font-family: var(--ds-font-mono);
  font-size: 12px;
  width: 160px;
  flex: none;
}
.policy-pick {
  flex: 1;
  min-width: 0;
}
.empty {
  color: var(--ds-text-dim);
  font-size: 12px;
  padding: 8px 0;
}
</style>
