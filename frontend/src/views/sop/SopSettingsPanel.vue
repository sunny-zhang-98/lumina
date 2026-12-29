<script setup lang="ts">
/**
 * SOP 壳设置弹窗 —— 编辑岗位元信息：提示词 / 默认模型 / 元工具 / 入口场景 / 依赖包。
 * 工具授权在 scene 里，不在这里。
 */
import { computed, ref, watch } from 'vue'
import { ElMessage } from 'element-plus'
import {
  getSopDetail,
  patchSopMeta,
  putScene,
  putSop,
  type SopDetail,
  type SopSpec,
} from '@/api/sop'
import { useChatSession } from '@/stores/session'

const props = defineProps<{
  sessionSopName: string | null
  mode?: 'edit' | 'create'
}>()

const session = useChatSession()
const providers = computed(() => session.providers)

const emit = defineEmits<{
  saved: [sopName: string]
  /** 点了「删除」并确认 —— 真删由外层做（列表、tab、选中项都归它管）。 */
  deleted: [sopName: string]
}>()

const mode = ref<'edit' | 'create'>(props.mode ?? 'edit')
const sopName = ref<string | null>(props.sessionSopName)

watch(
  () => props.sessionSopName,
  (n) => {
    sopName.value = n
  },
)

watch(
  () => props.mode,
  (m) => {
    if (m) mode.value = m
  },
)

const name = ref('')
const title = ref('')
const description = ref('')
const prompt = ref('')
const entryScene = ref('start')
const modelId = ref<string | null>(null)
const metaTools = ref(false)
const enableInvoke = ref(false)
const enableRequest = ref(false)
const saving = ref(false)

const baseDetail = ref<SopDetail | null>(null)
const baseHash = ref<string | null>(null)
const loading = ref(false)

const isCreate = computed(() => mode.value === 'create')

/** 入口场景下拉项：继承专用（inherit_only）的场景不能当入口，过滤掉；当前值不在列表里也保留。 */
const sceneOptions = computed<string[]>(() => {
  const names = (baseDetail.value?.scenes ?? [])
    .filter((s) => !s.inherit_only)
    .map((s) => s.name)
  const cur = entryScene.value.trim()
  if (cur && !names.includes(cur)) names.unshift(cur)
  if (!names.length) names.push('start')
  return names
})

watch(
  sopName,
  async (n) => {
    mode.value = 'edit'
    baseDetail.value = null
    baseHash.value = null
    if (!n) return
    loading.value = true
    try {
      const d = await getSopDetail(n)
      if (!d.ok || !d.spec) {
        ElMessage.error(d.errors.length ? d.errors.join('；') : 'SOP 加载失败')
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
      metaTools.value = d.spec.meta_tools
      enableInvoke.value = d.spec.enable_invoke
      enableRequest.value = d.spec.enable_request
    } catch (e) {
      ElMessage.error(`加载失败：${e instanceof Error ? e.message : String(e)}`)
    } finally {
      loading.value = false
    }
  },
  { immediate: true },
)

watch(metaTools, (on) => {
  if (!on) {
    enableInvoke.value = false
    enableRequest.value = false
  }
})

const canSave = computed(() => {
  if (saving.value || loading.value) return false
  if (isCreate.value) return name.value.trim().length > 0
  return !!baseDetail.value
})

/** 删除：确认后只 emit，真删（调接口 + 刷新列表）由外层做。 */
function askDelete(): void {
  if (!sopName.value) return
  emit('deleted', sopName.value)
}

async function save(): Promise<void> {
  saving.value = true
  try {
    const newName = name.value.trim()
    if (!newName) return
    const sceneName = entryScene.value.trim() || 'start'

    if (isCreate.value) {
      // 先建 sop.yaml 壳（save_scene 依赖它），再写入口 scene。
      const spec: SopSpec = {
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
      }
      await putSop(newName, spec, null)

      const entry = crypto.randomUUID()
      await putScene(
        newName,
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
      ElMessage.success('已创建')
      emit('saved', newName)
    } else {
      if (!sopName.value) return
      await patchSopMeta(
        sopName.value,
        {
          title: title.value,
          prompt: prompt.value,
          description: description.value,
          entry_scene: entryScene.value,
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
  <div class="rs-card">
    <div class="rs-body">
      <div class="rs-cols">
        <div class="rs-col">
          <label class="rs-label">名称</label>
          <input
            v-model="name"
            class="rs-name"
            :disabled="!isCreate"
            placeholder="SOP 名字（等于目录名，建好后不能改）"
          />

          <label class="rs-label">标题</label>
          <input v-model="title" class="rs-name" placeholder="界面上显示的名字，留空则用名字" />

          <label class="rs-label">系统提示词</label>
          <textarea v-model="prompt" class="rs-prompt" rows="18" />

          <label class="rs-label">入口场景（scene）</label>
          <el-select
            v-model="entryScene"
            style="width: 100%"
            size="large"
            placeholder="选择入口场景"
          >
            <el-option v-for="s in sceneOptions" :key="s" :label="s" :value="s" />
          </el-select>
        </div>

        <div class="rs-col">
          <div class="rs-col-head">
            <label class="rs-label">元工具</label>
            <div class="rs-meta-group">
              <label
                class="rs-meta-toggle"
                title="下发 tool.list / tool.detail —— 模型能查工具清单和参数。关掉则下面两项也无从生效。"
              >
                <input type="checkbox" v-model="metaTools" />
                <span>工具清单</span>
              </label>
              <label
                class="rs-meta-toggle"
                :class="{ 'is-off': !metaTools }"
                title="额外下发 tool.invoke —— 模型可以间接执行业务工具。需先开启工具清单。"
              >
                <input type="checkbox" v-model="enableInvoke" :disabled="!metaTools" />
                <span>执行工具</span>
              </label>
              <label
                class="rs-meta-toggle"
                :class="{ 'is-off': !metaTools }"
                title="额外下发 tool.request —— 模型可以申请把某个工具永久加进本角色。需先开启工具清单。"
              >
                <input type="checkbox" v-model="enableRequest" :disabled="!metaTools" />
                <span>申请加工具</span>
              </label>
            </div>
          </div>

          <div class="rs-row">
            <div class="rs-field">
              <label class="rs-label">默认模型</label>
              <select v-model="modelId">
                <option :value="null">使用系统默认</option>
                <template v-for="p in providers" :key="p.id">
                  <option v-for="m in p.models" :key="m.id" :value="m.id">
                    {{ p.label }} / {{ m.label }}
                  </option>
                </template>
              </select>
            </div>
          </div>

          <p class="rs-hint">工具授权在「SOP 管理」页的「场景」里配。</p>
        </div>
      </div>
    </div>

    <div class="rs-foot">
      <button
        v-if="!isCreate"
        class="ds-btn ds-btn--danger"
        :disabled="!sopName"
        @click="askDelete"
      >删除</button>
      <button class="ds-btn ds-btn--primary" :disabled="!canSave" @click="save">
        {{ saving ? (isCreate ? '创建中…' : '保存中…') : isCreate ? '创建' : '保存' }}
      </button>
    </div>
  </div>
</template>

<style scoped>
.rs-card {
  display: flex;
  flex-direction: column;
  height: min(680px, 72vh);
}

.rs-body {
  flex: 1;
  min-height: 0;
  padding: 16px 20px;
  display: flex;
  flex-direction: column;
  gap: 8px;
  /* 滚动交给两栏各自做，body 本身不滚 —— 否则右栏滚到底时左边提示词
     会跟着被推走，分栏的意义就没了 */
  overflow: hidden;
}

.rs-label {
  font-size: 0.78rem;
  color: var(--ds-text-soft);
  text-transform: uppercase;
  letter-spacing: 0.04em;
}

/* 列头：标签 + 元工具开关并排，不给开关单开一行 */
.rs-col-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
}

.rs-meta-toggle {
  display: flex;
  align-items: center;
  gap: 4px;
  font-size: 0.72rem;
  color: var(--ds-text-soft);
  cursor: pointer;
  user-select: none;
}

.rs-meta-toggle input {
  cursor: pointer;
}

/* 三个元工具开关横排。列头空间有限，用紧凑横排而不是竖着堆三行。 */
.rs-meta-group {
  display: flex;
  align-items: center;
  gap: 10px;
}

/* 依赖项未满足（基础开关没开）时置灰。仍可见，用户才知道有这么个能力。 */
.rs-meta-toggle.is-off {
  opacity: 0.45;
  cursor: not-allowed;
}
.rs-meta-toggle.is-off input {
  cursor: not-allowed;
}

/* 左右分栏：提示词在左（宽），工具在右（窄，可滚动） */
.rs-cols {
  display: flex;
  gap: 20px;
  min-height: 0;
  flex: 1;
}

.rs-col {
  display: flex;
  flex-direction: column;
  gap: 8px;
  min-width: 0;
}
.rs-col:first-child {
  flex: 1.6;
}
.rs-col:last-child {
  flex: 1;
  min-width: 220px;
}

.rs-prompt {
  width: 100%;
  flex: 1;
  min-height: 260px;
  padding: 10px 12px;
  border: 1px solid var(--ds-border-strong);
  border-radius: var(--ds-r-md);
  background: var(--ds-input-bg);
  color: var(--ds-text-strong);
  font-family: inherit;
  font-size: 0.88rem;
  line-height: 1.6;
  resize: none;
  outline: none;
  box-sizing: border-box;
}
.rs-name {
  width: 100%;
  padding: 8px 12px;
  border: 1px solid var(--ds-border-strong);
  border-radius: var(--ds-r-md);
  background: var(--ds-input-bg);
  color: var(--ds-text-strong);
  font-family: inherit;
  font-size: 0.92rem;
  outline: none;
  box-sizing: border-box;
}
.rs-prompt:focus {
  border-color: var(--ds-primary-border);
}

.rs-tools {
  display: flex;
  flex-direction: column;
  gap: 6px;
  overflow-y: auto;
  /* 撑满右栏剩余高度，和左边提示词框的底边对齐 */
  flex: 1;
  min-height: 0;
  padding-right: 4px;
}
.rs-tool {
  display: flex;
  align-items: center;
  gap: 8px;
  padding: 6px 10px;
  border: 1px solid var(--ds-border);
  border-radius: var(--ds-r-sm);
  background: var(--ds-surface-2);
}
.rs-tool-name {
  flex: 1;
  font-size: 0.82rem;
  font-family: var(--ds-font-mono);
}
.rs-flag {
  display: flex;
  align-items: center;
  gap: 4px;
  font-size: 0.75rem;
  color: var(--ds-text-soft);
  cursor: pointer;
}
.rs-tool-del {
  border: none;
  background: none;
  color: var(--ds-text-dim);
  cursor: pointer;
}
.rs-tool-del:hover {
  color: var(--ds-danger);
}

.rs-add {
  padding: 7px 10px;
  border: 1px dashed var(--ds-border-strong);
  border-radius: var(--ds-r-sm);
  background: none;
  color: var(--ds-text-soft);
  font-size: 0.82rem;
  cursor: pointer;
}
.rs-add:hover {
  border-color: var(--ds-primary);
  color: var(--ds-primary);
}

.rs-hint {
  font-size: 0.8rem;
  color: var(--ds-text-dim);
}

.rs-row {
  display: flex;
  gap: 16px;
  margin-top: 4px;
  flex-shrink: 0;
}
.rs-field {
  flex: 1;
  display: flex;
  flex-direction: column;
  gap: 4px;
}
.rs-field select {
  padding: 7px 10px;
  border: 1px solid var(--ds-border);
  border-radius: var(--ds-r-sm);
  background: var(--ds-surface);
  color: var(--ds-text);
  font-size: 0.85rem;
  font-family: inherit;
}

.rs-foot {
  display: flex;
  justify-content: flex-end;
  gap: 8px;
}
</style>
