<script setup lang="ts">
/**
 * 角色设置弹窗 —— **当前角色**的编辑器。
 *
 * 为什么不是角色列表：角色即流，进了会话角色就定了。这里能改的只是「这个角色
 * 长什么样」（提示词 / 工具 / 状态 / 默认模式），换角色不在这个弹窗的能力范围里
 * —— 那要回创建会话面板重开一个。
 *
 * 新建角色也不在这里：会话里的角色已经存在了。
 */
import { computed, ref, watch } from 'vue'
import { type Provider, type ToolDef } from '@/api/chat'
import { getSop, saveSop, patchSopMeta, type SopSpec } from '@/api/flow'
import ToolPickerModal from '@/components/ToolPickerModal.vue'
import { ElMessage } from 'element-plus'

const props = defineProps<{
  modelValue: boolean
  /** 要编辑哪份 SOP。`null` = 新建（此时 `mode` 是 'create'）。 */
  sopName: string | null
  allTools: ToolDef[]
  providers: Provider[]
  /** 'edit' = 编辑现有 SOP；'create' = 新建（`sopName` 是用户填的新名字）。 */
  mode?: 'edit' | 'create'
}>()

const emit = defineEmits<{
  'update:modelValue': [v: boolean]
  /** 保存成功：带上 SOP 名。 */
  saved: [sopName: string]
  refreshTools: []
}>()

const visible = computed({
  get: () => props.modelValue,
  set: v => emit('update:modelValue', v),
})

const name = ref('')
/** SOP 的显示标题。`name` 是目录名，改不了；标题随便改。 */
const title = ref('')
const prompt = ref('')
const tools = ref<{ name: string; auto_run: boolean }[]>([])
const modelId = ref<string | null>(null)
const modeId = ref<string | null>(null)
const saving = ref(false)

/** 本 SOP 已有的模式（`spec.modes`），下拉用。 */
const modes = ref<{ id: string; name: string }[]>([])

const isCreate = computed(() => props.mode === 'create')

/** 打开时手里的原始 spec —— 保存时以它为底，只覆盖本弹窗管的字段。 */
const baseSpec = ref<SopSpec | null>(null)
const baseHash = ref<string | null>(null)
const loading = ref(false)

/** 打开时才回填 —— 弹窗关着的时候外部改 SOP，不该把手里的编辑冲掉。 */
watch(
  () => props.modelValue,
  async open => {
    if (!open) return
    if (isCreate.value) {
      name.value = ''
      title.value = ''
      prompt.value = ''
      tools.value = []
      modelId.value = null
      modeId.value = null
      metaTools.value = false
      enableInvoke.value = false
      enableRequest.value = false
      modes.value = []
      baseSpec.value = null
      baseHash.value = null
      return
    }
    if (!props.sopName) return
    loading.value = true
    try {
      const d = await getSop(props.sopName)
      if (!d.ok || !d.spec) {
        // 加载失败：把后端给的逐条原因摆出来，别糊成一句。
        ElMessage.error(d.errors.length ? d.errors.join('；') : 'SOP 加载失败')
        visible.value = false
        return
      }
      const spec = d.spec
      baseSpec.value = spec
      baseHash.value = d.fingerprint
      name.value = spec.name
      title.value = spec.title ?? ''
      prompt.value = spec.prompt?.layout ?? ''
      tools.value = Object.entries(spec.tools ?? {}).map(([n, p]) => ({
        name: n,
        auto_run: p.auto_run,
      }))
      modelId.value = spec.default_model ?? null
      modeId.value = spec.default_mode ?? null
      metaTools.value = spec.meta_tools ?? false
      enableInvoke.value = spec.enable_invoke ?? false
      enableRequest.value = spec.enable_request ?? false
      modes.value = Object.entries(spec.modes ?? {}).map(([id, m]) => ({ id, name: m.name }))
    } catch (e) {
      ElMessage.error(`加载失败：${e instanceof Error ? e.message : String(e)}`)
      visible.value = false
    } finally {
      loading.value = false
    }
  },
  { immediate: true },
)

const showToolPicker = ref(false)

/**
 * 元工具开关，三个层级：
 * - `metaTools`：基础对 `tool.list` / `tool.detail`，让模型看得见工具清单和参数。
 * - `enableInvoke`：额外给 `tool.invoke`，模型才能间接触达业务工具 ——
 *   那一步受工作模式放行策略约束。
 * - `enableRequest`：额外给 `tool.request`，模型能申请把工具永久加进本角色。
 *
 * 后两个依赖第一个，后端校验会拦；这里也把复选框禁用掉，别让用户白点。
 */
const metaTools = ref(false)
const enableInvoke = ref(false)
const enableRequest = ref(false)

// 关掉基础开关时，把两个依赖项一并清掉。不依赖后端的校验报错 ——
// 校验会给出一句错误，但用户得自己回头找是哪个框的问题，体验差。
watch(metaTools, on => {
  if (!on) {
    enableInvoke.value = false
    enableRequest.value = false
  }
})

/** 打开工具选择时重取一次工具表：插件是页面加载之后才注册进来的。 */
function openToolPicker(): void {
  emit('refreshTools')
  showToolPicker.value = true
}

function addTool(name: string): void {
  if (tools.value.some(t => t.name === name)) return
  tools.value.push({ name, auto_run: true })
}

function removeTool(name: string): void {
  const i = tools.value.findIndex(t => t.name === name)
  if (i !== -1) tools.value.splice(i, 1)
}

const canSave = computed(() => {
  if (saving.value || loading.value) return false
  if (isCreate.value) return name.value.trim().length > 0
  return !!baseSpec.value
})

async function save(): Promise<void> {
  if (!props.sopName && !isCreate.value) return
  saving.value = true
  try {
    const toolsMap = Object.fromEntries(
      tools.value.map(t => [t.name, { auto_run: t.auto_run }]),
    )

    if (isCreate.value) {
      // 新建：整份 spec 一次写完，表单内容直接带上。只调一次接口。
      // 必须有一个起点节点，否则校验不通过（`entry` 得指向真实节点）。
      const entry = crypto.randomUUID()
      const newName = name.value.trim()
      await saveSop(
        newName,
        {
          apiVersion: 1,
          name: newName,
          title: title.value.trim() || null,
          description: null,
          version: null,
          prompt: { layout: prompt.value },
          tools: toolsMap,
          default_model: modelId.value || null,
          default_mode: modeId.value || null,
          meta_tools: metaTools.value,
          enable_invoke: enableInvoke.value,
          enable_request: enableRequest.value,
          modes: {},
          policies: {},
          scripts: {},
          entry,
          nodes: [{ id: entry, type: 'user_talk', title: '开始', config: {}, next: [] }],
        },
        null,
      )
      ElMessage.success('已创建')
      emit('saved', newName)
    } else {
      if (!props.sopName) return
      // 编辑：只发改动的那几项，节点 / 模式 / 策略原样不动 —— 后端保证不碰它们。
      await patchSopMeta(
        props.sopName,
        {
          title: title.value,
          prompt: prompt.value,
          tools: toolsMap,
          meta_tools: metaTools.value,
          enable_invoke: enableInvoke.value,
          enable_request: enableRequest.value,
          default_model: modelId.value ?? '',
          default_mode: modeId.value ?? '',
        },
        baseHash.value,
      )
      ElMessage.success('已保存')
      emit('saved', props.sopName)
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
  <Teleport to="body">
    <div v-if="visible" class="rs-overlay" @click.self="visible = false">
      <div class="rs-card">
        <header class="rs-head">
          <h2>{{ isCreate ? '新建 SOP' : (title || name || 'SOP 设置') }}</h2>
          <button class="rs-close" @click="visible = false"><Icon name="close" :size="14" /></button>
        </header>

        <div class="rs-body">
          <div class="rs-cols">
            <div class="rs-col">
              <label class="rs-label">名称</label>
              <input v-model="name" class="rs-name" :disabled="!isCreate" placeholder="SOP 名字（等于目录名，建好后不能改）" />

              <label class="rs-label">标题</label>
              <input v-model="title" class="rs-name" placeholder="界面上显示的名字，留空则用名字" />

              <label class="rs-label">系统提示词</label>
              <textarea v-model="prompt" class="rs-prompt" rows="18" />
            </div>

            <div class="rs-col">
              <div class="rs-col-head">
                <label class="rs-label">可用工具</label>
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
                    title="额外下发 tool.invoke —— 模型可以间接执行业务工具。是否放行由工作模式策略决定。需先开启工具清单。"
                  >
                    <input type="checkbox" v-model="enableInvoke" :disabled="!metaTools" />
                    <span>执行工具</span>
                  </label>
                  <label
                    class="rs-meta-toggle"
                    :class="{ 'is-off': !metaTools }"
                    title="额外下发 tool.request —— 模型可以申请把某个工具永久加进本角色。会改角色数据，调用固定走审批。需先开启工具清单。"
                  >
                    <input type="checkbox" v-model="enableRequest" :disabled="!metaTools" />
                    <span>申请加工具</span>
                  </label>
                </div>
              </div>
              <div class="rs-tools">
                <div v-for="t in tools" :key="t.name" class="rs-tool">
                  <code class="rs-tool-name">{{ t.name }}</code>
                  <label class="rs-flag">
                    <input type="checkbox" :checked="t.auto_run" @change="t.auto_run = !t.auto_run" />
                    <span>{{ t.auto_run ? '自动' : '确认' }}</span>
                  </label>
                  <button class="rs-tool-del" title="移除" @click="removeTool(t.name)"><Icon name="close" :size="12" /></button>
                </div>
                <div v-if="tools.length === 0" class="rs-hint">还没有工具。</div>
                <button class="rs-add" @click="openToolPicker">＋ 添加工具</button>
              </div>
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
            <div class="rs-field">
              <label
                class="rs-label"
                title="这个角色的流默认用哪套工作模式（元工具间接调用的放行策略）"
              >默认工作模式</label>
              <select v-model="modeId">
                <option :value="null">不指定（间接调用一律拒绝）</option>
                <option v-for="m in modes" :key="m.id" :value="m.id">{{ m.name }}</option>
              </select>
            </div>
          </div>
        </div>

        <footer class="rs-foot">
          <button class="btn" @click="visible = false">取消</button>
          <button class="btn btn-primary" :disabled="!canSave" @click="save">
            {{ saving ? (isCreate ? '创建中…' : '保存中…') : (isCreate ? '创建' : '保存') }}
          </button>
        </footer>
      </div>
    </div>
  </Teleport>

  <ToolPickerModal
    v-model:visible="showToolPicker"
    :allTools="allTools"
    :existing="tools.map(t => t.name)"
    @pick="addTool"
  />
</template>

<style scoped>
.rs-overlay {
  position: fixed;
  inset: 0;
  z-index: 900;
  display: flex;
  align-items: center;
  justify-content: center;
  background: var(--ds-overlay);
}

.rs-card {
  width: min(920px, 94vw);
  height: min(680px, 88vh);
  display: flex;
  flex-direction: column;
  border-radius: var(--ds-r-lg);
  background: var(--ds-surface);
  box-shadow: var(--ds-shadow-modal);
}

.rs-head {
  display: flex;
  align-items: center;
  padding: 16px 20px;
  border-bottom: 1px solid var(--ds-border);
}
.rs-head h2 {
  margin: 0;
  font-size: 1.05rem;
  flex: 1;
}
.rs-close {
  border: none;
  background: none;
  color: var(--ds-text-soft);
  font-size: 1rem;
  cursor: pointer;
}
.rs-close:hover {
  color: var(--ds-danger);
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

.rs-meta-toggle input { cursor: pointer; }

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
.rs-meta-toggle.is-off input { cursor: not-allowed; }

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
  padding: 12px 20px;
  border-top: 1px solid var(--ds-border);
}
</style>
