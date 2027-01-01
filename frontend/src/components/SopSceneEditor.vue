<script setup lang="ts">
/**
 * 场景能力编辑：工具引用 + 策略引用 + extends / remove。
 *
 * 场景就是包 —— 直接选本 SOP 的工具和策略，并可继承其他场景。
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
import ScenePolicyBoard from '@/components/policy/ScenePolicyBoard.vue'
import SceneResourcesEditor from '@/components/SceneResourcesEditor.vue'
import ToolPickerModal from '@/components/ToolPickerModal.vue'
import SceneNodeChain from '@/components/flow/SceneNodeChain.vue'

const props = defineProps<{ sop: string }>()
const emit = defineEmits<{ changed: [] }>()

const scenes = ref<SceneMeta[]>([])
const sceneName = ref('')
const spec = ref<SceneSpec | null>(null)
const tools = ref<ToolItem[]>([])
const policies = ref<PolicyItem[]>([])
const loading = ref(false)
const toolPicker = ref(false)

/** 主体 tab：工具 / 策略 / 资源。 */
const tab = ref<'tools' | 'policies' | 'resources'>('tools')

/** 当前场景已挂的策略名（工具级 + 场景级，去重）。 */
const boundPolicies = computed<string[]>(() => {
  const s = spec.value
  if (!s) return []
  const set = new Set<string>(s.policies)
  for (const g of Object.values(s.tools)) for (const p of g.policies) set.add(p)
  return [...set]
})

/**
 * 策略面板回写：按每条策略所属工具重新分配。
 *
 * - 工具在本场景 → 写进 `spec.tools[tool].policies`（保持给定顺序）；
 * - 工具没选 → 写进 `spec.policies`（场景级引用）。
 * danger 全局生效，不参与场景引用，直接跳过。
 */
function onPolicySave(names: string[]): void {
  const s = spec.value
  if (!s) return
  const kindOf = new Map(policies.value.map((p) => [p.name, p.kind]))
  const toolOf = new Map(policies.value.map((p) => [p.name, p.tool]))
  const inScene = new Set(Object.keys(s.tools))
  const sceneLevel: string[] = []
  for (const g of Object.values(s.tools)) g.policies = []
  for (const n of names) {
    if (!kindOf.has(n)) continue
    if (kindOf.get(n) === 'danger') continue
    const t = toolOf.get(n) ?? ''
    const g = s.tools[t]
    if (g && inScene.has(t)) g.policies.push(n)
    else sceneLevel.push(n)
  }
  s.policies = sceneLevel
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

/** 场景级资源规则（v-model 代理到 spec.resources）。 */
const sceneResources = computed<import('@/api/sop').ResourceRule[]>({
  get: () => spec.value?.resources ?? [],
  set: (rules) => {
    if (spec.value) spec.value.resources = rules
  },
})

/** 资源规则都没命中时的默认档位（v-model 代理到 spec.resource_default）。 */
const sceneResourceDefault = computed<import('@/api/sop').ResourceMode>({
  get: () => spec.value?.resource_default ?? 'ask',
  set: (mode) => {
    if (spec.value) spec.value.resource_default = mode
  },
})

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
        </div>
        <div class="scene-list">
          <div
            v-for="s in scenes"
            :key="s.name"
            class="ds-item ds-item--inline"
            :class="{ active: s.name === sceneName }"
            @click="sceneName = s.name"
          >
            <span class="ds-item__name scene-title">{{ s.title || s.name }}</span>
            <span v-if="s.is_entry" class="ds-item__flag">入口</span>
            <span
              v-if="s.inherit_only"
              class="ds-item__flag ds-item__flag--dim"
              title="仅用于继承，不能入栈"
              >仅继承</span
            >
          </div>
          <div v-if="!scenes.length" class="empty">还没有场景。</div>
        </div>
      </aside>

      <div class="main">
        <div class="head">
          <strong class="cur-scene">{{ sceneName }}</strong>
          <el-button
            :disabled="!sceneName"
            class="head-del"
            type="danger"
            plain
            @click="removeScene(sceneName)"
            >删除</el-button
          >
          <el-button type="primary" @click="save">保存</el-button>
        </div>

        <SceneNodeChain
          v-if="sceneName"
          :sop-name="props.sop"
          :scene-name="sceneName"
          :steps="spec?.steps ?? []"
          :scenes="scenes"
          @changed="() => { void loadAll(); emit('changed') }"
        />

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
            <span class="lbl">仅继承</span>
            <el-checkbox v-model="spec.inherit_only">
              只能被其他场景继承，不能入栈
            </el-checkbox>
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

          <el-tabs v-model="tab" class="main-tabs">
            <el-tab-pane label="工具" name="tools">
              <div class="sec-title">工具（{{ selectedTools.length }}）</div>
              <div class="tool-pick-bar">
                <el-button size="small" type="primary" @click="toolPicker = true"
                  >＋ 选工具</el-button
                >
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
                  <el-button size="small" link type="danger" @click="removeTool(n)">移除</el-button>
                </div>
              </div>

              <ToolPickerModal
                v-model:visible="toolPicker"
                :existing="selectedTools"
                @pick="addTool"
              />
            </el-tab-pane>

            <el-tab-pane :label="`策略（${boundPolicies.length}）`" name="policies">
              <ScenePolicyBoard
                :sop="props.sop"
                :bound-names="boundPolicies"
                :scene-tools="selectedTools"
                @save="onPolicySave"
                @changed="loadAll"
                @close="tab = 'tools'"
              />
            </el-tab-pane>

            <el-tab-pane :label="`资源（${spec?.resources?.length ?? 0}）`" name="resources">
              <SceneResourcesEditor
                v-model="sceneResources"
                v-model:resource-default="sceneResourceDefault"
              />
            </el-tab-pane>
          </el-tabs>
        </template>
      </div>
    </div>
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
.scene-title {
  flex: 1;
  min-width: 0;
  font-size: 0.85rem;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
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
/* 删除靠右：和保存挤在一头，场景名左边占满 */
.head-del {
  margin-left: auto;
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
