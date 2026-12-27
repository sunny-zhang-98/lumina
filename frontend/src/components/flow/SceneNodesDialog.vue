<script setup lang="ts">
/**
 * 节点清单弹窗 —— 只做「看 / 改标题 / 改出口」，不画线。
 *
 * 每次打开拉一遍当前场景的 steps，改完点保存整份 PUT。
 */
import { computed, ref, watch } from 'vue'
import { ElDialog, ElMessage } from 'element-plus'
import 'element-plus/es/components/dialog/style/css'
import { JsonForms } from '@jsonforms/vue'
import { elRenderers } from '@/components/input/jsonformsRenderers'
import { useChatSession } from '@/stores/session'
import type { ToolDef } from '@/api/chat'
import {
  listScenes,
  getScene,
  putScene,
  type SceneSpec,
  type SceneMeta,
  type SceneStep,
  type NextStep,
  type StepType,
} from '@/api/sop'

const visible = defineModel<boolean>('modelValue', { default: false })

const props = defineProps<{
  sopName?: string | null
  currentScene?: string | null
}>()

const TYPE_LABEL: Record<StepType, string> = {
  user_talk: '用户对话',
  send_command: '发指令',
  tool_call: '调用工具',
}

const scenes = ref<SceneMeta[]>([])
const sceneName = ref('')
const spec = ref<SceneSpec | null>(null)
const loading = ref(false)
/** 每个 scene 的节点缓存，供「改出口」时选目标节点。 */
const stepsCache = ref<Record<string, SceneStep[]>>({})

// ── 工具参数 ──────────────────────────────────────────────────────────────

/** 全部工具定义（参数表单的 schema 来源）。 */
const session = useChatSession()
const toolDefs = computed<ToolDef[]>(() => session.allTools)

/** 正在编辑参数的那个节点 id（空 = 没展开）。 */
const editingParams = ref('')

const renderers = elRenderers

function toolDefOf(step: SceneStep): ToolDef | null {
  const name = String(step.config?.tool ?? '')
  if (!name) return null
  return toolDefs.value.find((t) => t.name === name) ?? null
}

function toggleParams(step: SceneStep): void {
  editingParams.value = editingParams.value === step.id ? '' : step.id
}

function setParams(step: SceneStep, data: Record<string, unknown>): void {
  step.config = { ...step.config, params: data ?? {} }
}

async function loadScenes(): Promise<void> {
  if (!props.sopName) return
  scenes.value = await listScenes(props.sopName)
  const cur =
    props.currentScene && scenes.value.some((s) => s.name === props.currentScene)
      ? props.currentScene
      : (scenes.value.find((s) => s.is_entry)?.name ?? scenes.value[0]?.name ?? '')
  sceneName.value = cur
  await Promise.all(
    scenes.value.map(async (s) => {
      if (!stepsCache.value[s.name]) {
        try {
          stepsCache.value[s.name] = (await getScene(props.sopName!, s.name)).steps
        } catch {
          stepsCache.value[s.name] = []
        }
      }
    }),
  )
  await loadSpec()
}

async function loadSpec(): Promise<void> {
  if (!props.sopName || !sceneName.value) return
  loading.value = true
  try {
    spec.value = await getScene(props.sopName, sceneName.value)
    stepsCache.value[sceneName.value] = spec.value.steps
  } finally {
    loading.value = false
  }
}

watch(visible, (v) => {
  if (v) void loadScenes()
})

watch(sceneName, () => {
  void loadSpec()
})

// ── 出口编辑 ──────────────────────────────────────────────────────────────

function sceneOptions(): Array<{ value: string; label: string }> {
  return [
    { value: '', label: '本场景' },
    ...scenes.value
      .filter((s) => s.name !== sceneName.value)
      .map((s) => ({ value: s.name, label: s.name })),
  ]
}

function nodeOptions(scene: string | null | undefined): Array<{ value: string; label: string }> {
  const name = scene || sceneName.value
  const nodes = stepsCache.value[name] ?? []
  return [
    { value: '', label: '场景入口' },
    ...nodes.map((n) => ({ value: n.id, label: n.title || n.id.slice(0, 8) })),
  ]
}

function nextScene(next: NextStep): string {
  return next.scene ?? ''
}

function nextNode(next: NextStep): string {
  return next.node ?? ''
}

function setNextScene(next: NextStep, v: string): void {
  if (v === '') delete next.scene
  else next.scene = v
  // 换场景后，节点回落成「场景入口」最稳
  delete next.node
}

function setNextNode(next: NextStep, v: string): void {
  if (v === '') delete next.node
  else next.node = v
}

function addNext(step: SceneStep): void {
  step.next.push({})
}

function removeNext(step: SceneStep, i: number): void {
  step.next.splice(i, 1)
}

async function save(): Promise<void> {
  if (!props.sopName || !sceneName.value || !spec.value) return
  try {
    await putScene(props.sopName, sceneName.value, spec.value, null)
    stepsCache.value[sceneName.value] = spec.value.steps
    ElMessage.success('已保存')
  } catch (e) {
    ElMessage.error(`保存失败：${e instanceof Error ? e.message : String(e)}`)
  }
}

const entryId = computed(() => spec.value?.entry)
</script>

<template>
  <ElDialog
    v-model="visible"
    title="节点清单"
    width="720px"
    top="6vh"
    append-to-body
    destroy-on-close
  >
    <div v-if="props.sopName" class="sn-root">
      <div class="sn-bar">
        <label class="sn-label">场景</label>
        <select v-model="sceneName" class="sn-select">
          <option v-for="s in scenes" :key="s.name" :value="s.name">
            {{ s.title || s.name }}{{ s.is_entry ? '（入口）' : '' }}
          </option>
        </select>
        <span class="sn-count">{{ spec?.steps.length ?? 0 }} 个节点</span>
        <button type="button" class="sn-save" @click="save">保存</button>
      </div>

      <div v-if="loading" class="sn-empty">加载中…</div>
      <div v-else-if="spec" class="sn-list">
        <div
          v-for="step in spec.steps"
          :key="step.id"
          class="sn-node"
          :class="{ 'is-entry': step.id === entryId }"
        >
          <span class="sn-type" :class="`t-${step.type}`">{{ TYPE_LABEL[step.type] }}</span>
          <input v-model="step.title" class="sn-title" />
          <span v-if="step.id === entryId" class="sn-entry">入口</span>

          <template v-if="step.type === 'tool_call'">
            <div class="sn-tool">
              <span class="sn-tool-name">{{ String(step.config?.tool ?? '') || '未选择工具' }}</span>
              <button
                v-if="toolDefOf(step)"
                type="button"
                class="sn-params-btn"
                @click="toggleParams(step)"
              >{{ editingParams === step.id ? '收起参数' : '编辑参数' }}</button>
            </div>
            <div v-if="editingParams === step.id && toolDefOf(step)" class="sn-params">
              <JsonForms
                :schema="toolDefOf(step)!.parameters ?? {}"
                :data="(step.config?.params as Record<string, unknown>) ?? {}"
                :renderers="renderers"
                        @change="(ev: { data: Record<string, unknown> }) => setParams(step, ev.data)"
              />
            </div>
          </template>

          <div class="sn-nexts">
            <div v-for="(next, i) in step.next" :key="i" class="sn-next">
              <span class="sn-arrow">→</span>
              <select
                :value="nextScene(next)"
                class="sn-select"
                @change="(e) => setNextScene(next, (e.target as HTMLSelectElement).value)"
              >
                <option v-for="o in sceneOptions()" :key="o.value" :value="o.value">
                  {{ o.label }}
                </option>
              </select>
              <select
                :value="nextNode(next)"
                class="sn-select"
                @change="(e) => setNextNode(next, (e.target as HTMLSelectElement).value)"
              >
                <option v-for="o in nodeOptions(nextScene(next))" :key="o.value" :value="o.value">
                  {{ o.label }}
                </option>
              </select>
              <button type="button" class="sn-x" @click="removeNext(step, i)">×</button>
            </div>
            <button type="button" class="sn-add" @click="addNext(step)">+ 出口</button>
          </div>
        </div>
      </div>
      <div v-else class="sn-empty">这个场景没有节点。</div>
    </div>
    <p v-else class="sn-empty">这个会话没有绑定 SOP。</p>
  </ElDialog>
</template>

<style scoped>
.sn-root {
  display: flex;
  flex-direction: column;
  gap: 10px;
}
.sn-bar {
  display: flex;
  align-items: center;
  gap: 8px;
  font-size: 12px;
}
.sn-label {
  color: var(--ds-text-dim);
}
.sn-select {
  font: inherit;
  padding: 2px 6px;
  border: 1px solid var(--ds-border);
  border-radius: var(--ds-r-sm);
  background: var(--ds-surface);
  color: var(--ds-text);
  max-width: 180px;
}
.sn-count {
  color: var(--ds-text-dim);
}
.sn-save {
  margin-left: auto;
  padding: 4px 14px;
  border: none;
  border-radius: var(--ds-r-sm);
  background: var(--ds-primary, #4f8cff);
  color: #fff;
  font: inherit;
  cursor: pointer;
}
.sn-empty {
  color: var(--ds-text-dim);
  font-size: 12px;
  padding: 8px 0;
}
.sn-list {
  display: flex;
  flex-direction: column;
  gap: 8px;
  max-height: 60vh;
  overflow-y: auto;
}
.sn-node {
  display: flex;
  flex-direction: column;
  gap: 6px;
  padding: 8px;
  border: 1px solid var(--ds-border);
  border-radius: var(--ds-r-md);
  background: var(--ds-surface);
}
.sn-node.is-entry {
  border-color: #12897f;
}
.sn-type {
  align-self: flex-start;
  padding: 1px 6px;
  border-radius: var(--ds-r-sm);
  font-size: 11px;
  color: var(--ds-text-dim);
  border: 1px solid var(--ds-border);
}
.sn-type.t-send_command {
  border-color: var(--ds-success);
}
.sn-type.t-user_talk {
  border-color: var(--ds-primary, #4f8cff);
}
.sn-title {
  font: inherit;
  font-size: 13px;
  padding: 4px 6px;
  border: 1px solid var(--ds-border);
  border-radius: var(--ds-r-sm);
  background: var(--ds-surface);
  color: var(--ds-text);
}
.sn-entry {
  font-size: 11px;
  color: #12897f;
}
.sn-tool {
  display: flex;
  align-items: center;
  gap: 8px;
  font-size: 12px;
}
.sn-tool-name {
  font-family: ui-monospace, monospace;
  color: var(--ds-text-soft);
}
.sn-params-btn {
  border: 1px solid var(--ds-border);
  background: transparent;
  color: var(--ds-text-dim);
  font-size: 11px;
  cursor: pointer;
  border-radius: var(--ds-r-sm);
  padding: 1px 8px;
}
.sn-params {
  padding: 8px 10px;
  border: 1px solid var(--ds-border);
  border-radius: var(--ds-r-sm);
  background: var(--ds-surface-2, #fafafa);
}
.sn-params :deep(.el-form-item__label) {
  color: var(--ds-text-dim);
}
.sn-nexts {
  display: flex;
  flex-direction: column;
  gap: 4px;
}
.sn-next {
  display: flex;
  align-items: center;
  gap: 6px;
}
.sn-arrow {
  color: var(--ds-text-dim);
}
.sn-x {
  border: none;
  background: transparent;
  color: var(--ds-danger);
  cursor: pointer;
  font-size: 14px;
}
.sn-add {
  align-self: flex-start;
  border: 1px dashed var(--ds-border);
  background: transparent;
  color: var(--ds-text-dim);
  font-size: 12px;
  cursor: pointer;
  border-radius: var(--ds-r-sm);
  padding: 2px 8px;
}
</style>
