<script setup lang="ts">
/**
 * 场景弹窗 —— 新建 / 编辑共用（`scene` prop 非空 = 编辑）。
 *
 * 字段：名称（文件名，必填）/ 标题 / 提示词（persona.layout）/ 权限（工具授权 + 按名字绑策略）。
 * 新建出来的场景是空的（steps: []，entry 是 nil uuid），和 `>` 手打新建那条路一致；只建不进入。
 *
 * 工具选择与 `SopSceneEditor` 对齐：`＋ 选工具` → ToolPickerModal（系统工具 + 插件）。
 * 策略只按名字选已有的，不在场景里写策略。
 */
import { computed, reactive, ref, watch } from 'vue'
import { ElDialog, ElMessage } from 'element-plus'
import 'element-plus/es/components/dialog/style/css'
import { getScene, listScenes, putScene, type SceneMeta, type SceneSpec, type ResourceRule } from '@/api/sop'
import SceneResourcesEditor from '@/components/SceneResourcesEditor.vue'
import { confirmSceneCreate } from '@/composables/sceneCreate'
import { listPolicies, type PolicyItem } from '@/api/items'
import ToolPickerModal from '@/components/ToolPickerModal.vue'

const visible = defineModel<boolean>('modelValue', { default: false })

const props = defineProps<{
  sopName?: string | null
  /** 非空 = 编辑该场景；空 = 新建。 */
  scene?: string | null
}>()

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
})

const policies = ref<PolicyItem[]>([])

const scenes = ref<SceneMeta[]>([]) // 可选继承的场景（排除自己）

const toolPicker = ref(false)

const pickedTools = computed(() => Object.keys(form.tools))

const isEdit = computed(() => Boolean(props.scene))

function fillForm(spec?: SceneSpec): void {
  form.name = spec?.name ?? ''
  form.title = spec?.title ?? ''
  form.prompt = spec?.persona?.layout ?? ''
  form.tools = { ...(spec?.tools ?? {}) }
  form.directPolicies = [...(spec?.policies ?? [])]
  form.extends = [...(spec?.extends ?? [])]
  form.inherit_only = spec?.inherit_only ?? false
  form.resources = spec?.resources ? [...spec.resources] : []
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
  scenes.value.map((s) => s.name).filter((n) => n !== (props.scene ?? '')),
)

async function loadPolicies(): Promise<void> {
  if (!props.sopName) return
  try {
    policies.value = await listPolicies(props.sopName)
  } catch (e) {
    console.error('加载策略失败:', e)
  }
}

watch(
  [visible, () => props.sopName],
  async ([v, sop]) => {
    if (!v || !sop) return
    fillForm()
    void loadPolicies()
    void loadScenes()
    if (!props.scene) return
    try {
      fillForm(await getScene(sop, props.scene))
    } catch (e) {
      console.error('加载场景失败:', e)
    }
  },
)

function addTool(n: string): void {
  if (form.tools[n]) return
  form.tools[n] = { auto_run: false, policies: [] }
}

function removeTool(n: string): void {
  delete form.tools[n]
}

const canSubmit = computed(() => {
  const n = form.name.trim()
  return n.length > 0 && !/\s/.test(n)
})

async function submit(): Promise<void> {
  if (!props.sopName || !canSubmit.value) return
  const n = form.name.trim()
  try {
    if (props.scene) {
      const cur = await getScene(props.sopName, props.scene)
      await putScene(
        props.sopName,
        n,
        {
          ...cur,
          name: n,
          title: form.title.trim() || null,
          persona: form.prompt.trim() ? { layout: form.prompt } : null,
          tools: form.tools,
          policies: form.directPolicies,
          extends: form.extends,
          inherit_only: form.inherit_only,
          resources: form.resources,
        },
        null,
      )
      ElMessage.success('已保存')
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
      })
      ElMessage.success('已新建场景')
    }
    visible.value = false
  } catch (e) {
    ElMessage.error(`${isEdit.value ? '保存' : '新建'}失败：${e instanceof Error ? e.message : String(e)}`)
  }
}
</script>

<template>
  <ElDialog
    v-model="visible"
    :title="isEdit ? '编辑场景' : '新建场景'"
    width="640px"
    top="8vh"
    append-to-body
    destroy-on-close
  >
    <div v-if="props.sopName" class="sc-root">
      <div class="sc-row">
        <label class="sc-label">名称</label>
        <input v-model="form.name" class="sc-input" placeholder="场景名（文件名，不可重复）" />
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
          rows="5"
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
        <SceneResourcesEditor v-model="form.resources" />
      </div>
    </div>

    <template #footer>
      <el-button @click="visible = false">取消</el-button>
      <el-button type="primary" :disabled="!canSubmit" @click="submit"
        >{{ isEdit ? '保存' : '新建' }}</el-button
      >
    </template>
  </ElDialog>
</template>

<style scoped>
.sc-root {
  display: flex;
  flex-direction: column;
  gap: 10px;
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
