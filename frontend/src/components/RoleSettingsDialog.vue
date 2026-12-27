<script setup lang="ts">
/**
 * SOP 壳设置弹窗（v2）—— 编辑岗位元信息：提示词 / 默认模型 / 元工具 / 入口场景 / 依赖包。
 * 工具授权在 scene 里，不在这里。
 */
import { computed, ref, watch } from 'vue'
import { ElMessage } from 'element-plus'
import { ElDialog } from 'element-plus'
import 'element-plus/es/components/dialog/style/css'
import {
  getSopDetailV2,
  patchSopMetaV2,
  putScene,
  putSopV2,
  type SopDetailV2,
  type SopSpecV2,
} from '@/api/v2'
import { useChatSession } from '@/stores/session'

const props = defineProps<{
  sessionSopName: string | null
}>()

const session = useChatSession()
const providers = computed(() => session.providers)

const emit = defineEmits<{
  saved: [sopName: string]
}>()

const visible = ref(false)
const mode = ref<'edit' | 'create'>('edit')
const sopName = ref<string | null>(null)

function open(m: 'edit' | 'create', name: string | null): void {
  mode.value = m
  sopName.value = name
  visible.value = true
}

defineExpose({
  openRoleEditor: () => open('edit', props.sessionSopName),
  openCreateRole: () => open('create', null),
  openEditSop: (name: string) => open('edit', name),
  anyOpen: () => visible.value,
})

const name = ref('')
const title = ref('')
const description = ref('')
const prompt = ref('')
const entryScene = ref('start')
const modelId = ref<string | null>(null)
const toolsPacks = ref('')
const policiesPacks = ref('')
const metaTools = ref(false)
const enableInvoke = ref(false)
const enableRequest = ref(false)
const saving = ref(false)

const baseDetail = ref<SopDetailV2 | null>(null)
const baseHash = ref<string | null>(null)
const loading = ref(false)

const isCreate = computed(() => mode.value === 'create')

watch(
  () => visible.value,
  async open => {
    if (!open) return
    if (isCreate.value) {
      name.value = ''
      title.value = ''
      description.value = ''
      prompt.value = ''
      entryScene.value = 'start'
      modelId.value = null
      toolsPacks.value = ''
      policiesPacks.value = ''
      metaTools.value = false
      enableInvoke.value = false
      enableRequest.value = false
      baseDetail.value = null
      baseHash.value = null
      return
    }
    if (!sopName.value) return
    loading.value = true
    try {
      const d = await getSopDetailV2(sopName.value)
      if (!d.ok || !d.spec) {
        ElMessage.error(d.errors.length ? d.errors.join('；') : 'SOP 加载失败')
        visible.value = false
        return
      }
      baseDetail.value = d
      baseHash.value = d.fingerprint
      name.value = d.spec.name
      title.value = d.spec.title ?? ''
      description.value = d.spec.description ?? ''
      prompt.value = d.spec.prompt?.layout ?? ''
      entryScene.value = d.spec.entry_scene
      modelId.value = d.spec.default_model ?? null
      toolsPacks.value = (d.spec.requires?.tools ?? []).join(', ')
      policiesPacks.value = (d.spec.requires?.policies ?? []).join(', ')
      metaTools.value = d.spec.meta_tools
      enableInvoke.value = d.spec.enable_invoke
      enableRequest.value = d.spec.enable_request
    } catch (e) {
      ElMessage.error(`加载失败：${e instanceof Error ? e.message : String(e)}`)
      visible.value = false
    } finally {
      loading.value = false
    }
  },
  { immediate: true },
)

watch(metaTools, on => {
  if (!on) {
    enableInvoke.value = false
    enableRequest.value = false
  }
})

function splitList(v: string): string[] {
  return v.split(',').map(s => s.trim()).filter(Boolean)
}

const canSave = computed(() => {
  if (saving.value || loading.value) return false
  if (isCreate.value) return name.value.trim().length > 0
  return !!baseDetail.value
})

async function save(): Promise<void> {
  saving.value = true
  try {
    const newName = name.value.trim()
    if (!newName) return
    const sceneName = entryScene.value.trim() || 'start'

    if (isCreate.value) {
      // 先建入口 scene（会创建 SOP 目录），再写壳。
      const entry = crypto.randomUUID()
      await putScene(newName, sceneName, {
        apiVersion: 2,
        name: sceneName,
        title: null,
        persona: null,
        uses: { tools: [], policies: [] },
        tools: {},
        entry,
        steps: [{ id: entry, type: 'user_talk', title: '开始', config: {}, next: [] }],
      }, null)
      const spec: SopSpecV2 = {
        apiVersion: 2,
        name: newName,
        title: title.value.trim() || null,
        description: description.value.trim() || null,
        version: null,
        prompt: { layout: prompt.value },
        default_model: modelId.value || null,
        meta_tools: metaTools.value,
        enable_invoke: enableInvoke.value,
        enable_request: enableRequest.value,
        entry_scene: sceneName,
        requires: { tools: splitList(toolsPacks.value), policies: splitList(policiesPacks.value) },
        scripts: {},
      }
      await putSopV2(newName, spec, null)
      ElMessage.success('已创建')
      emit('saved', newName)
    } else {
      if (!sopName.value) return
      await patchSopMetaV2(
        sopName.value,
        {
          title: title.value,
          prompt: prompt.value,
          description: description.value,
          entry_scene: entryScene.value,
          requires: { tools: splitList(toolsPacks.value), policies: splitList(policiesPacks.value) },
          meta_tools: metaTools.value,
          enable_invoke: enableInvoke.value,
          enable_request: enableRequest.value,
          default_model: modelId.value ?? '',
        },
        baseHash.value,
      )
      ElMessage.success('已保存')
      emit('saved', sopName.value)
    }
    visible.value = false
  } catch (e) {
    const status = (e as { status?: number }).status
    ElMessage.error(
      status === 409
        ? '磁盘上的 SOP 被外部改动过，请关掉重开再改'
        : `保存失败：${e instanceof Error ? e.message : String(e)}`,
    )
  } finally {
    saving.value = false
  }
}
</script>

<template>
  <ElDialog
    v-model="visible"
    :title="isCreate ? '新建 SOP' : (title || name || 'SOP 设置')"
    width="860px"
    top="6vh"
    append-to-body
    destroy-on-close
    :close-on-click-modal="false"
  >
    <div class="rs-body">
      <div class="rs-cols">
        <div class="rs-col">
          <label class="rs-label">名称</label>
          <input v-model="name" class="rs-input" :disabled="!isCreate" placeholder="SOP 名字（等于目录名，建好后不能改）" />

          <label class="rs-label">标题</label>
          <input v-model="title" class="rs-input" placeholder="界面上显示的名字，留空则用名字" />

          <label class="rs-label">系统提示词</label>
          <textarea v-model="prompt" class="rs-prompt" rows="16" />

          <label class="rs-label">入口场景（scene）</label>
          <input v-model="entryScene" class="rs-input" placeholder="start" />
        </div>

        <div class="rs-col">
          <label class="rs-label">默认模型</label>
          <select v-model="modelId" class="rs-input">
            <option :value="null">使用系统默认</option>
            <template v-for="p in providers" :key="p.id">
              <option v-for="m in p.models" :key="m.id" :value="m.id">
                {{ p.label }} / {{ m.label }}
              </option>
            </template>
          </select>

          <div class="rs-meta">
            <label class="rs-meta-toggle" title="下发 tool.list / tool.detail">
              <input type="checkbox" v-model="metaTools" />
              <span>工具清单</span>
            </label>
            <label class="rs-meta-toggle" :class="{ 'is-off': !metaTools }" title="额外下发 tool.invoke">
              <input type="checkbox" v-model="enableInvoke" :disabled="!metaTools" />
              <span>执行工具</span>
            </label>
            <label class="rs-meta-toggle" :class="{ 'is-off': !metaTools }" title="额外下发 tool.request">
              <input type="checkbox" v-model="enableRequest" :disabled="!metaTools" />
              <span>申请加工具</span>
            </label>
          </div>

          <label class="rs-label">依赖的工具包（逗号分隔）</label>
          <input v-model="toolsPacks" class="rs-input" placeholder="如 base_tools" />

          <label class="rs-label">依赖的策略包（逗号分隔）</label>
          <input v-model="policiesPacks" class="rs-input" placeholder="如 base_policies" />

          <p class="rs-hint">工具授权在 scene 里配（场景管理页）。这里只声明岗位级依赖包。</p>
        </div>
      </div>
    </div>

    <template #footer>
      <button class="rs-btn" @click="visible = false">取消</button>
      <button class="rs-btn primary" :disabled="!canSave" @click="save">
        {{ saving ? (isCreate ? '创建中…' : '保存中…') : (isCreate ? '创建' : '保存') }}
      </button>
    </template>
  </ElDialog>
</template>

<style scoped>
.rs-body { padding: 16px 20px; }
.rs-cols { display: flex; gap: 20px; }
.rs-col { flex: 1; display: flex; flex-direction: column; gap: 8px; min-width: 0; }
.rs-label { font-size: 0.78rem; color: var(--ds-text-soft); text-transform: uppercase; letter-spacing: 0.04em; }
.rs-input {
  width: 100%;
  padding: 8px 12px;
  border: 1px solid var(--ds-border-strong);
  border-radius: var(--ds-r-md);
  background: var(--ds-input-bg);
  color: var(--ds-text-strong);
  font-family: inherit;
  font-size: 0.9rem;
  box-sizing: border-box;
  outline: none;
}
.rs-prompt {
  width: 100%;
  flex: 1;
  min-height: 240px;
  padding: 10px 12px;
  border: 1px solid var(--ds-border-strong);
  border-radius: var(--ds-r-md);
  background: var(--ds-input-bg);
  color: var(--ds-text-strong);
  font-family: inherit;
  font-size: 0.88rem;
  line-height: 1.6;
  resize: vertical;
  box-sizing: border-box;
  outline: none;
}
.rs-meta { display: flex; gap: 12px; flex-wrap: wrap; }
.rs-meta-toggle { display: flex; align-items: center; gap: 4px; font-size: 0.75rem; color: var(--ds-text-soft); cursor: pointer; user-select: none; }
.rs-meta-toggle input { cursor: pointer; }
.rs-meta-toggle.is-off { opacity: 0.45; cursor: not-allowed; }
.rs-hint { font-size: 0.75rem; color: var(--ds-text-dim); line-height: 1.5; }
.rs-btn { padding: 6px 12px; border: 1px solid var(--ds-border-strong); border-radius: var(--ds-r-sm); background: var(--ds-surface); color: var(--ds-text); font-size: 0.82rem; cursor: pointer; }
.rs-btn.primary { border-color: var(--ds-primary, #4f8cff); background: var(--ds-primary, #4f8cff); color: #fff; }
.rs-btn:disabled { opacity: 0.5; cursor: not-allowed; }
</style>
