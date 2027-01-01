<script setup lang="ts">
/**
 * 场景弹窗 —— 新建 / 编辑共用（`scene` prop 非空 = 初始编辑它）。
 *
 * 左边是场景列表（可切换），右边是当前场景的编辑表单。
 * 右边顶部有「节点链」区：和 FlowBar 用同一个 `FlowChain`，点节点打开
 * `StepEditPopover` 改标题 / 类型 / 配置 / 出口（保存直接落库，不等外层保存）。
 *
 * 字段：名称（文件名，必填）/ 标题 / 提示词（persona.layout）/ 权限（工具授权 + 按名字绑策略）。
 * 新建出来的场景是空的（steps: []，entry 是 nil uuid），和 `>` 手打新建那条路一致；只建不进入。
 */
import { computed, reactive, ref, watch } from 'vue'
import { ElDialog, ElMessage, ElMessageBox } from 'element-plus'
import 'element-plus/es/components/dialog/style/css'
import {
  deleteScene,
  getScene,
  listScenes,
  putScene,
  renameScene,
  type SceneMeta,
  type SceneSpec,
  type ResourceRule,
  type ResourceMode,
} from '@/api/sop'
import SceneResourcesEditor from '@/components/SceneResourcesEditor.vue'
import { confirmSceneCreate } from '@/composables/sceneCreate'
import { listPolicies, type PolicyItem } from '@/api/items'
import ToolPickerModal from '@/components/ToolPickerModal.vue'
import SceneNodeChain from '@/components/flow/SceneNodeChain.vue'

const visible = defineModel<boolean>('modelValue', { default: false })

const props = defineProps<{
  sopName?: string | null
  /** 非空 = 编辑该场景；空 = 新建。 */
  scene?: string | null
}>()

const emit = defineEmits<{ changed: [] }>()

/** 当前右侧打开的是哪个场景（空串 = 新建表单）。 */
const activeScene = ref('')

const form = reactive({
  name: '',
  title: '',
  prompt: '',
  /** 工具名 → 授权（auto_run + 绑定的策略名）。 */
  tools: {} as Record<string, { auto_run: boolean; policies: string[] }>,
  /** 直接引用（不绑工具）的策略名。 */
  directPolicies: [] as string[],
  /** 继承的场景名。 */
  extends: [] as string[],
  /** 只作父场景用：能被继承，不能入栈。 */
  inherit_only: false,
  /** 场景级资源规则。 */
  resources: [] as ResourceRule[],
  /** 资源规则全部未命中时的默认档位。 */
  resource_default: 'ask' as ResourceMode,
})

/** 当前场景的节点链（完整 step 上下文） */
const steps = ref<SceneSpec['steps']>([])

const policies = ref<PolicyItem[]>([])

const scenes = ref<SceneMeta[]>([])

const toolPicker = ref(false)

const pickedTools = computed(() => Object.keys(form.tools))

const isEdit = computed(() => Boolean(activeScene.value))

const isEntry = computed(
  () => scenes.value.find((s) => s.name === activeScene.value)?.is_entry ?? false,
)

function fillForm(spec?: SceneSpec): void {
  form.name = spec?.name ?? ''
  form.title = spec?.title ?? ''
  form.prompt = spec?.persona?.layout ?? ''
  form.tools = { ...(spec?.tools ?? {}) }
  form.directPolicies = [...(spec?.policies ?? [])]
  form.extends = [...(spec?.extends ?? [])]
  form.inherit_only = spec?.inherit_only ?? false
  form.resources = spec?.resources ? [...spec.resources] : []
  form.resource_default = spec?.resource_default ?? 'ask'
  steps.value = spec?.steps ? JSON.parse(JSON.stringify(spec.steps)) : []
}

async function loadScenes(): Promise<void> {
  if (!props.sopName) return
  try {
    scenes.value = await listScenes(props.sopName)
  } catch (e) {
    console.error('加载场景列表失败:', e)
  }
}

const otherScenes = computed(() =>
  scenes.value.map((s) => s.name).filter((n) => n !== activeScene.value),
)

async function loadPolicies(): Promise<void> {
  if (!props.sopName) return
  try {
    policies.value = await listPolicies(props.sopName)
  } catch (e) {
    console.error('加载策略失败:', e)
  }
}

/** 载入某个场景到表单；空串 = 新建。 */
async function loadScene(name: string): Promise<void> {
  activeScene.value = name
  if (!name || !props.sopName) {
    fillForm()
    return
  }
  try {
    fillForm(await getScene(props.sopName, name))
  } catch (e) {
    console.error('加载场景失败:', e)
    fillForm()
  }
}

watch(
  [visible, () => props.sopName],
  async ([v, sop]) => {
    if (!v || !sop) return
    fillForm()
    void loadPolicies()
    void loadScenes()
    const init = props.scene ?? ''
    if (!init) return
    await loadScene(init)
  },
)

function startNew(): void {
  void loadScene('')
}

function addTool(n: string): void {
  if (form.tools[n]) return
  form.tools[n] = { auto_run: false, policies: [] }
}

function removeTool(n: string): void {
  delete form.tools[n]
}

const canSubmit = computed(() => {
  if (isEdit.value) return true
  const n = form.name.trim()
  return n.length > 0 && !/\s/.test(n)
})

async function submit(): Promise<void> {
  if (!props.sopName || !canSubmit.value) return
  const n = form.name.trim()
  try {
    if (activeScene.value) {
      const cur = await getScene(props.sopName, activeScene.value)
      await putScene(
        props.sopName,
        activeScene.value,
        {
          ...cur,
          title: form.title.trim() || null,
          persona: form.prompt.trim() ? { layout: form.prompt } : null,
          tools: form.tools,
          policies: form.directPolicies,
          extends: form.extends,
          inherit_only: form.inherit_only,
          resources: form.resources,
          resource_default: form.resource_default,
          steps: steps.value,
        },
        null,
      )
      ElMessage.success('已保存')
      emit('changed')
    } else {
      await confirmSceneCreate(props.sopName, {
        name: n,
        title: form.title.trim() || null,
        prompt: form.prompt,
        tools: form.tools,
        policies: form.directPolicies,
        extends: form.extends,
        inherit_only: form.inherit_only,
        resources: form.resources,
        resource_default: form.resource_default,
      })
      ElMessage.success('已新建场景')
      emit('changed')
      visible.value = false
    }
  } catch (e) {
    ElMessage.error(`${isEdit.value ? '保存' : '新建'}失败：${e instanceof Error ? e.message : String(e)}`)
  }
}

async function renameCurrent(): Promise<void> {
  const old = activeScene.value
  if (!old || !props.sopName) return
  let to = ''
  try {
    const r = await ElMessageBox.prompt(
      '新场景名（不能含空白，不能与已有场景重名）',
      '重命名场景',
      {
        inputValue: old,
        confirmButtonText: '重命名',
        cancelButtonText: '取消',
        inputValidator: (v: string) => {
          const t = (v ?? '').trim()
          if (!t) return '不能为空'
          if (/\s/.test(t)) return '不能含空白'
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
    await renameScene(props.sopName, old, to)
  } catch (e) {
    ElMessage.error(`重命名失败：${e instanceof Error ? e.message : String(e)}`)
    return
  }
  ElMessage.success('已重命名')
  await loadScenes()
  await loadScene(to)
  emit('changed')
}

async function removeCurrent(): Promise<void> {
  const name = activeScene.value
  if (!name || !props.sopName) return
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
    await deleteScene(props.sopName, name)
  } catch (e) {
    ElMessage.error(`删除失败：${e instanceof Error ? e.message : String(e)}`)
    return
  }
  ElMessage.success('已删除')
  fillForm()
  activeScene.value = ''
  await loadScenes()
  emit('changed')
}

</script>

<template>
  <ElDialog
    v-model="visible"
    :title="isEdit ? '编辑场景' : '新建场景'"
    width="900px"
    top="6vh"
    append-to-body
    destroy-on-close
  >
    <div v-if="props.sopName" class="sc-layout">
      <!-- ── 左：场景列表 ── -->
      <aside class="sc-side">
        <div class="sc-side-head">
          <span>场景</span>
          <button type="button" class="sc-add" title="新建场景" @click="startNew">＋</button>
        </div>
        <div class="sc-scene-list">
          <button
            v-for="s in scenes"
            :key="s.name"
            type="button"
            class="sc-scene-item"
            :class="{ active: s.name === activeScene }"
            @click="loadScene(s.name)"
          >
            <span class="sc-scene-text">
              <span class="sc-scene-title">{{ s.title || s.name }}</span>
              <span v-if="s.title" class="sc-scene-name">{{ s.name }}</span>
            </span>
            <span v-if="s.is_entry" class="sc-flag">入口</span>
            <span
              v-if="s.inherit_only"
              class="sc-flag sc-flag--dim"
              title="仅用于继承，不能入栈"
              >仅继承</span
            >
          </button>
          <div v-if="!scenes.length" class="sc-empty">还没有场景。</div>
        </div>
      </aside>

      <!-- ── 右：编辑区 ── -->
      <div class="sc-root">
        <SceneNodeChain
          v-if="isEdit"
          :sop-name="props.sopName"
          :scene-name="activeScene"
          :steps="steps"
          :scenes="scenes"
          @changed="() => { void loadScene(activeScene); void loadScenes() }"
        />

        <div class="sc-row">
          <label class="sc-label">名称</label>
          <input
            v-if="!isEdit"
            v-model="form.name"
            class="sc-input"
            placeholder="场景名（文件名，不可重复）"
          />
          <span v-else class="sc-name-text">{{ activeScene }}</span>
          <button v-if="isEdit" type="button" class="sc-rename" @click="renameCurrent">
            重命名
          </button>
        </div>
        <div class="sc-row">
          <label class="sc-label">标题</label>
          <input v-model="form.title" class="sc-input" placeholder="展示用标题（不填用名称）" />
        </div>
        <div class="sc-row">
          <label class="sc-label">提示词</label>
          <textarea
            v-model="form.prompt"
            class="sc-textarea"
            rows="4"
            placeholder="这个场景的人格 / 提示词（不填则沿用 SOP 提示词）"
          />
        </div>

        <div class="sc-row">
          <label class="sc-label">继承</label>
          <el-select
            v-model="form.extends"
            multiple
            filterable
            placeholder="选择继承的场景"
            class="sc-select"
          >
            <el-option v-for="n in otherScenes" :key="n" :label="n" :value="n" />
          </el-select>
        </div>

        <div class="sc-row">
          <label class="sc-label">仅继承</label>
          <el-checkbox v-model="form.inherit_only">
            只能被其他场景继承，不能入栈
          </el-checkbox>
        </div>

        <div class="sc-section">
          <div class="sc-sec-title">工具（{{ pickedTools.length }}）</div>
          <div class="sc-tool-pick">
            <el-button size="small" type="primary" @click="toolPicker = true">＋ 选工具</el-button>
            <span class="sc-hint">从系统工具和插件里选</span>
          </div>

          <div v-if="pickedTools.length" class="sc-tool-list">
            <div v-for="n in pickedTools" :key="n" class="sc-tool-row">
              <span class="sc-tool-name">{{ n }}</span>
              <el-checkbox v-model="form.tools[n]!.auto_run">自动运行</el-checkbox>
              <el-select
                v-model="form.tools[n]!.policies"
                multiple
                filterable
                collapse-tags
                placeholder="按名字绑定策略"
                class="sc-pol-select"
              >
                <el-option v-for="p in policies" :key="p.name" :label="p.name" :value="p.name" />
              </el-select>
              <el-button size="small" link type="danger" @click="removeTool(n)">移除</el-button>
            </div>
          </div>

          <ToolPickerModal v-model:visible="toolPicker" :existing="pickedTools" @pick="addTool" />
        </div>

        <div class="sc-section">
          <div class="sc-sec-title">直接引用的策略（{{ form.directPolicies.length }}）</div>
          <el-select
            v-model="form.directPolicies"
            multiple
            filterable
            placeholder="按策略自身的工具名生效（不绑定）"
            class="sc-select"
          >
            <el-option
              v-for="p in policies"
              :key="p.name"
              :label="`${p.name}（${p.chinese_name || p.kind}）`"
              :value="p.name"
            />
          </el-select>
        </div>

        <div class="sc-section">
          <SceneResourcesEditor v-model="form.resources" v-model:resource-default="form.resource_default" />
        </div>
      </div>
    </div>

    <template #footer>
      <el-button
        v-if="isEdit"
        type="danger"
        plain
        :disabled="isEntry"
        :title="isEntry ? '入口场景不能删除' : ''"
        @click="removeCurrent"
        >删除场景</el-button
      >
      <el-button @click="visible = false">取消</el-button>
      <el-button type="primary" :disabled="!canSubmit" @click="submit"
        >{{ isEdit ? '保存' : '新建' }}</el-button
      >
    </template>
  </ElDialog>
</template>

<style scoped>
.sc-layout {
  display: flex;
  gap: 16px;
  min-height: 320px;
}

/* ── 左：场景列表 ── */
.sc-side {
  flex: 0 0 180px;
  display: flex;
  flex-direction: column;
  gap: 6px;
  border-right: 1px solid var(--ds-border);
  padding-right: 12px;
}

.sc-side-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  font-size: 12px;
  color: var(--ds-text-dim);
}

.sc-add {
  width: 20px;
  height: 20px;
  padding: 0;
  border: 1px solid var(--ds-border);
  border-radius: var(--ds-r-sm);
  background: transparent;
  color: var(--ds-text-dim);
  line-height: 1;
  cursor: pointer;
}
.sc-add:hover {
  color: var(--ds-primary, #4f8cff);
  border-color: var(--ds-primary, #4f8cff);
}

.sc-scene-list {
  flex: 1;
  min-height: 0;
  overflow-y: auto;
  display: flex;
  flex-direction: column;
  gap: 4px;
}

.sc-scene-item {
  display: flex;
  align-items: center;
  gap: 4px;
  width: 100%;
  padding: 4px 6px;
  border: 1px solid transparent;
  border-radius: var(--ds-r-sm);
  background: transparent;
  color: var(--ds-text);
  font-size: 12px;
  text-align: left;
  cursor: pointer;
}
.sc-scene-item:hover {
  background: var(--ds-surface-2);
}
.sc-scene-item.active {
  border-color: var(--ds-primary, #4f8cff);
  background: color-mix(in srgb, var(--ds-primary, #4f8cff) 12%, transparent);
}

.sc-scene-text {
  flex: 1;
  min-width: 0;
  display: flex;
  flex-direction: column;
  line-height: 1.25;
}

.sc-scene-title {
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.sc-scene-name {
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  font-size: 10px;
  color: var(--ds-text-dim);
}

.sc-flag {
  flex: none;
  padding: 0 4px;
  border-radius: var(--ds-r-lg);
  background: color-mix(in srgb, var(--ds-primary, #4f8cff) 16%, transparent);
  color: var(--ds-primary, #4f8cff);
  font-size: 10px;
}
.sc-flag--dim {
  color: var(--ds-text-dim);
  background: transparent;
  border: 1px solid var(--ds-border);
}

.sc-empty {
  color: var(--ds-text-dim);
  font-size: 12px;
  padding: 4px 0;
}

/* ── 右：编辑区 ── */
.sc-root {
  flex: 1;
  min-width: 0;
  display: flex;
  flex-direction: column;
  gap: 10px;
  overflow: auto;
  max-height: 68vh;
}

.sc-node-chain {
  display: flex;
  flex-direction: column;
  gap: 4px;
  padding-bottom: 8px;
  border-bottom: 1px solid var(--ds-border);
}

.sc-row {
  display: flex;
  align-items: flex-start;
  gap: 8px;
}

.sc-label {
  flex: 0 0 56px;
  padding-top: 6px;
  font-size: 13px;
  color: var(--ds-text-dim);
}

.sc-input,
.sc-textarea {
  flex: 1;
  padding: 6px 8px;
  border: 1px solid var(--ds-border);
  border-radius: var(--ds-r-sm);
  background: var(--ds-surface);
  color: var(--ds-text);
  font-size: 13px;
}

.sc-textarea {
  resize: vertical;
  font-family: inherit;
  line-height: 1.5;
}

.sc-name-text {
  flex: 1;
  padding: 6px 0;
  font-size: 13px;
  color: var(--ds-text-dim);
  user-select: text;
}

.sc-rename {
  flex: none;
  padding: 6px 10px;
  border: 1px solid var(--ds-border);
  border-radius: var(--ds-r-sm);
  background: transparent;
  color: var(--ds-text);
  font-size: 12px;
  cursor: pointer;
}
.sc-rename:hover {
  color: var(--ds-primary, #4f8cff);
  border-color: var(--ds-primary, #4f8cff);
}

.sc-section {
  display: flex;
  flex-direction: column;
  gap: 6px;
  padding-top: 6px;
  border-top: 1px solid var(--ds-border);
}

.sc-sec-title {
  font-size: 12px;
  font-weight: 600;
  color: var(--ds-text-dim);
}

.sc-tool-pick {
  display: flex;
  align-items: center;
  gap: 8px;
}

.sc-hint {
  font-size: 12px;
  color: var(--ds-text-dim);
}

.sc-tool-list {
  display: flex;
  flex-direction: column;
  gap: 6px;
}

.sc-tool-row {
  display: flex;
  align-items: center;
  gap: 8px;
}

.sc-tool-name {
  flex: 0 0 180px;
  font-size: 12px;
  color: var(--ds-text);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.sc-pol-select {
  flex: 1;
  min-width: 0;
}

.sc-select {
  width: 100%;
}
</style>
