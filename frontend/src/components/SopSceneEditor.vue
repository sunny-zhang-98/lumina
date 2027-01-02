<script setup lang="ts">
/**
 * 场景编辑：基础信息 / 工具 / 策略 / 资源 四个 TAB，各自独立保存。
 *
 * - 基础信息（标题 / 提示词 / 继承 / 仅继承）：手动点「保存基础信息」；
 * - 工具（工具授权 + remove）/ 策略 / 资源：改完自动保存（debounce）。
 *
 * 链（`entry` / `steps`）不在这里改，只归 FlowBar。
 */
import { computed, nextTick, ref, watch } from 'vue'
import { ElMessage, ElMessageBox } from 'element-plus'
import {
  listScenes,
  getScene,
  deleteScene,
  renameScene,
  patchSceneMeta,
  putSceneTools,
  putScenePolicies,
  putSceneResources,
  type SceneMeta,
  type SceneSpec,
  type ToolGrant,
  type ResourceRule,
  type ResourceMode,
} from '@/api/sop'
import {
  confirmSceneCreate,
  isValidSceneName,
  SCENE_NAME_RE,
} from '@/composables/sceneCreate'
import { listTools, listPolicies, type ToolItem, type PolicyItem } from '@/api/items'
import ScenePolicyBoard from '@/components/policy/ScenePolicyBoard.vue'
import SceneResourcesEditor from '@/components/SceneResourcesEditor.vue'
import ToolPickerModal from '@/components/ToolPickerModal.vue'

const props = defineProps<{ sop: string; initialScene?: string | null }>()
const emit = defineEmits<{ changed: [] }>()

const scenes = ref<SceneMeta[]>([])
const sceneName = ref('')
const spec = ref<SceneSpec | null>(null)
const tools = ref<ToolItem[]>([])
const policies = ref<PolicyItem[]>([])
const loading = ref(false)
const toolPicker = ref(false)

/** 主体 tab。 */
const tab = ref<'basic' | 'tools' | 'policies' | 'resources'>('basic')

/** 加载中 / 刚切换场景时抑制自动保存。 */
let suppress = false

/** 当前场景引用的策略名（= spec.policies）。 */
const boundPolicies = computed<string[]>(() => spec.value?.policies ?? [])

/** 策略面板回写：danger 全局生效不参与场景引用，直接过滤掉。 */
function onPolicySave(names: string[]): void {
  const s = spec.value
  if (!s) return
  const kindOf = new Map(policies.value.map((p) => [p.name, p.kind]))
  const next: string[] = []
  for (const n of names) {
    if (!kindOf.has(n)) continue
    if (kindOf.get(n) === 'danger') continue
    if (!next.includes(n)) next.push(n)
  }
  s.policies = next
}

/** 只重拉场景列表（重命名后场景名变了，列表要跟上）。 */
async function loadItems(): Promise<void> {
  if (!props.sop) return
  const sc = await listScenes(props.sop)
  scenes.value = sc
  if (!sc.some((s) => s.name === sceneName.value)) {
    sceneName.value = sc.find((s) => s.is_entry)?.name ?? sc[0]?.name ?? ''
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
    // 指定了要定位的场景且在列表里 → 选它；否则退回入口场景 / 第一个。
    const init = props.initialScene ?? ''
    if (init && sc.some((s) => s.name === init)) {
      sceneName.value = init
    } else if (!sc.some((s) => s.name === sceneName.value)) {
      sceneName.value = sc.find((s) => s.is_entry)?.name ?? sc[0]?.name ?? ''
    }
    await loadScene()
  } finally {
    loading.value = false
  }
}

/** 新建中（左侧列表暂时没有这个场景）。 */
const isNew = ref(false)
/** 新建表单草稿。 */
const newForm = ref({ name: '' })

/** 当前场景是不是入口场景（入口场景不能删）。 */
const isEntryScene = computed(
  () => scenes.value.find((s) => s.name === sceneName.value)?.is_entry ?? false,
)

/** 载入某个场景到 spec（`spec` 为 null 时退出新建态）。 */
async function loadScene(): Promise<void> {
  isNew.value = false
  if (!props.sop || !sceneName.value) {
    spec.value = null
    return
  }
  suppress = true
  try {
    spec.value = await getScene(props.sop, sceneName.value)
    await nextTick()
  } finally {
    suppress = false
  }
}

/** 左侧「＋」：进入新建表单。 */
function startNew(): void {
  isNew.value = true
  sceneName.value = ''
  spec.value = null
  newForm.value = { name: '' }
}

/** 新建场景：只建不进入（与 `>` 手打同一条路）。 */
const canCreate = computed(() => {
  const n = newForm.value.name.trim()
  return isValidSceneName(n) && !scenes.value.some((s) => s.name === n)
})

async function createScene(): Promise<void> {
  if (!props.sop || !canCreate.value) return
  const n = newForm.value.name.trim()
  try {
    await confirmSceneCreate(props.sop, n)
    ElMessage.success('已新建场景')
    emit('changed')
    isNew.value = false
    sceneName.value = n
    await loadAll()
  } catch (e) {
    ElMessage.error(`新建失败：${e instanceof Error ? e.message : String(e)}`)
  }
}

/** 重命名当前场景（只能用字母、数字、下划线，不能重名）。 */
async function renameCurrent(): Promise<void> {
  const old = sceneName.value
  if (!old || !props.sop) return
  let to = ''
  try {
    const r = await ElMessageBox.prompt(
      '新场景名（只能用字母、数字、下划线，且不能以数字开头；不能与已有场景重名）',
      '重命名场景',
      {
        inputValue: old,
        confirmButtonText: '重命名',
        cancelButtonText: '取消',
        inputValidator: (v: string) => {
          const t = (v ?? '').trim()
          if (!t) return '不能为空'
          if (!SCENE_NAME_RE.test(t)) return '只能用字母、数字、下划线，且不能以数字开头'
          if (t === old) return '和原名相同'
          if (scenes.value.some((s) => s.name === t)) return '已有同名场景'
          return true
        },
      },
    )
    to = (r.value ?? '').trim()
  } catch {
    return
  }
  try {
    await renameScene(props.sop, old, to)
  } catch (e) {
    ElMessage.error(`重命名失败：${e instanceof Error ? e.message : String(e)}`)
    return
  }
  ElMessage.success('已重命名')
  await loadItems()
  await loadScene()
  emit('changed')
}

watch(
  () => props.sop,
  () => {
    void loadAll()
  },
  { immediate: true },
)
watch(
  () => props.initialScene,
  (n) => {
    if (n && scenes.value.some((s) => s.name === n)) sceneName.value = n
  },
)
watch(sceneName, () => {
  void loadScene()
})

const toolNames = computed(() => tools.value.map((t) => t.name))
const policyNames = computed(() => policies.value.map((p) => p.name))

/** 场景级资源规则（v-model 代理到 spec.resources）。 */
const sceneResources = computed<ResourceRule[]>({
  get: () => spec.value?.resources ?? [],
  set: (rules) => {
    if (spec.value) spec.value.resources = rules
  },
})

/** 资源规则都没命中时的默认档位（v-model 代理到 spec.resource_default）。 */
const sceneResourceDefault = computed<ResourceMode>({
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
    const next: Record<string, ToolGrant> = {}
    for (const n of names) {
      next[n] = cur[n] ?? { auto_run: false }
    }
    spec.value.tools = next
  },
})

function addTool(name: string): void {
  if (!spec.value) return
  if (spec.value.tools[name]) return
  spec.value.tools[name] = { auto_run: false }
}

function removeTool(name: string): void {
  if (!spec.value) return
  delete spec.value.tools[name]
}

function setAutoRun(name: string, v: boolean): void {
  const g = spec.value?.tools[name]
  if (g) g.auto_run = v
}

/** persona 的提示词：写到 spec.persona.layout，空则整段清掉。 */
const scenePrompt = computed<string>({
  get: () => spec.value?.persona?.layout ?? '',
  set: (v) => {
    if (!spec.value) return
    spec.value.persona = v.trim() ? { layout: v } : null
  },
})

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

// ── 保存：基础信息手动，其余自动（debounce） ──

/** 基础信息保存中。 */
const savingBasic = ref(false)

/** 后台自动保存状态：'' | 正在保存的 tab。 */
const autoSaving = ref<'' | 'tools' | 'policies' | 'resources'>('')
const autoSavedAt = ref(0)

/** 自动保存：值变了 debounce 后写回后端（只写该 tab 的字段）。 */
function autoSave(getter: () => string, run: () => Promise<void>): void {
  let timer: ReturnType<typeof setTimeout> | null = null
  watch(getter, () => {
    if (suppress) return
    if (timer) clearTimeout(timer)
    timer = setTimeout(() => {
      timer = null
      void run()
    }, 400)
  })
}

async function saveBasic(): Promise<void> {
  if (!props.sop || !sceneName.value || !spec.value) return
  savingBasic.value = true
  try {
    await patchSceneMeta(props.sop, sceneName.value, {
      title: spec.value.title ?? null,
      persona: spec.value.persona ?? null,
      extends: spec.value.extends ?? [],
      inherit_only: spec.value.inherit_only ?? false,
    })
    ElMessage.success('已保存基础信息')
    emit('changed')
  } catch (e) {
    ElMessage.error(`保存失败：${e instanceof Error ? e.message : String(e)}`)
  } finally {
    savingBasic.value = false
  }
}

async function saveTools(): Promise<void> {
  if (!props.sop || !sceneName.value || !spec.value) return
  autoSaving.value = 'tools'
  try {
    await putSceneTools(props.sop, sceneName.value, {
      tools: spec.value.tools ?? {},
      remove: spec.value.remove ?? [],
    })
    autoSavedAt.value = Date.now()
  } catch (e) {
    ElMessage.error(`保存工具失败：${e instanceof Error ? e.message : String(e)}`)
  } finally {
    autoSaving.value = ''
  }
}

async function savePolicies(): Promise<void> {
  if (!props.sop || !sceneName.value || !spec.value) return
  autoSaving.value = 'policies'
  try {
    await putScenePolicies(props.sop, sceneName.value, spec.value.policies ?? [])
    autoSavedAt.value = Date.now()
  } catch (e) {
    ElMessage.error(`保存策略失败：${e instanceof Error ? e.message : String(e)}`)
  } finally {
    autoSaving.value = ''
  }
}

async function saveResources(): Promise<void> {
  if (!props.sop || !sceneName.value || !spec.value) return
  autoSaving.value = 'resources'
  try {
    await putSceneResources(props.sop, sceneName.value, {
      resources: spec.value.resources ?? [],
      resource_default: spec.value.resource_default ?? 'ask',
    })
    autoSavedAt.value = Date.now()
  } catch (e) {
    ElMessage.error(`保存资源失败：${e instanceof Error ? e.message : String(e)}`)
  } finally {
    autoSaving.value = ''
  }
}

autoSave(
  () => JSON.stringify([spec.value?.tools ?? {}, spec.value?.remove ?? []]),
  saveTools,
)
autoSave(() => JSON.stringify(spec.value?.policies ?? []), savePolicies)
autoSave(
  () => JSON.stringify([spec.value?.resources ?? [], spec.value?.resource_default ?? null]),
  saveResources,
)
</script>

<template>
  <div class="editor">
    <div class="split">
      <aside class="scene-side">
        <div class="side-head">
          <span>场景</span>
          <el-button link size="small" title="新建场景" @click="startNew">＋</el-button>
        </div>
        <div class="scene-list">
          <div
            v-for="s in scenes"
            :key="s.name"
            class="ds-item ds-item--inline"
            :class="{ active: !isNew && s.name === sceneName }"
            @click="isNew ? (isNew = false) : (sceneName = s.name)"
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

      <div class="scene-main">
        <!-- 新建场景 -->
        <template v-if="isNew">
          <div class="head">
            <strong class="cur-scene">新建场景</strong>
            <el-button class="head-del" @click="startNew">取消</el-button>
            <el-button type="primary" :disabled="!canCreate" @click="createScene">新建</el-button>
          </div>
          <div class="row">
            <span class="lbl">名称</span>
            <el-input
              v-model="newForm.name"
              placeholder="场景名（文件名，必填；只能用字母、数字、下划线）"
            />
          </div>
        </template>

        <template v-else>
          <div class="head">
            <strong class="cur-scene ds-item__name">{{ sceneName }}</strong>
            <el-button v-if="sceneName" link size="small" @click="renameCurrent">重命名</el-button>
            <el-button
              :disabled="!sceneName || isEntryScene"
              :title="isEntryScene ? '入口场景不能删除' : ''"
              class="head-del"
              type="danger"
              plain
              @click="removeScene(sceneName)"
              >删除</el-button
            >
            <span class="auto-hint">{{
              autoSaving ? '保存中…' : autoSavedAt ? '已自动保存' : ''
            }}</span>
          </div>

          <div v-if="loading" class="empty">加载中…</div>
          <div v-else-if="!spec" class="empty">这个 SOP 还没有场景。</div>
          <template v-else>
            <el-tabs v-model="tab" class="main-tabs">
              <el-tab-pane label="基础信息" name="basic">
                <div class="row">
                  <span class="lbl">标题</span>
                  <el-input
                    :model-value="spec.title ?? ''"
                    placeholder="展示用标题（不填用名称）"
                    @update:model-value="spec.title = $event || null"
                  />
                </div>
                <div class="row">
                  <span class="lbl">提示词</span>
                  <el-input
                    v-model="scenePrompt"
                    type="textarea"
                    :rows="4"
                    placeholder="这个场景的人格 / 提示词（不填则沿用 SOP 提示词）"
                  />
                </div>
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
                  <el-button type="primary" :loading="savingBasic" @click="saveBasic"
                    >保存基础信息</el-button
                  >
                </div>
              </el-tab-pane>

              <el-tab-pane :label="`工具（${selectedTools.length}）`" name="tools">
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
                    <el-button size="small" link type="danger" @click="removeTool(n)"
                      >移除</el-button
                    >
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
                  @save="onPolicySave"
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
.scene-main {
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
.auto-hint {
  font-size: 12px;
  color: var(--ds-text-dim);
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
  margin-top: 8px;
}
.tool-pick-bar {
  display: flex;
  align-items: center;
  gap: 8px;
  margin-top: 8px;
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
.empty {
  color: var(--ds-text-dim);
  font-size: 12px;
  padding: 8px 0;
}
</style>
