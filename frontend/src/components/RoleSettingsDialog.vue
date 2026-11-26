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
import { createRole, updateRole, type Provider, type Role, type ToolDef, type ToolSetting } from '@/api/chat'
import ToolPickerModal from '@/components/ToolPickerModal.vue'
import { ElMessage } from 'element-plus'

const props = defineProps<{
  modelValue: boolean
  role: Role | null
  allTools: ToolDef[]
  providers: Provider[]
  /** 'edit' = 编辑现有角色；'create' = 新建角色（role 为 null） */
  mode?: 'edit' | 'create'
}>()

const emit = defineEmits<{
  'update:modelValue': [v: boolean]
  saved: [role: Role]
  refreshTools: []
}>()

const visible = computed({
  get: () => props.modelValue,
  set: v => emit('update:modelValue', v),
})

const name = ref('')
const prompt = ref('')
const tools = ref<ToolSetting[]>([])
const modelId = ref<string | null>(null)
const modeId = ref<string | null>(null)
const saving = ref(false)

const workModes = ref<{ id: string; name: string }[]>([])

const isCreate = computed(() => props.mode === 'create')

/** 打开时才回填 —— 弹窗关着的时候外部改角色，不该把手里的编辑冲掉。 */
watch(
  () => props.modelValue,
  open => {
    if (!open) return
    if (isCreate.value) {
      name.value = ''
      prompt.value = ''
      tools.value = []
      modelId.value = null
      modeId.value = null
      metaTools.value = false
      void loadModes()
      return
    }
    if (!props.role) return
    name.value = props.role.name
    prompt.value = props.role.system_prompt
    tools.value = props.role.tools.map(t => ({ ...t }))
    modelId.value = props.role.default_model_id ?? null
    modeId.value = props.role.default_mode_id ?? null
    metaTools.value = props.role.meta_tools ?? false
    void loadModes()
  },
  { immediate: true },
)

async function loadModes(): Promise<void> {
  try {
    const res = await fetch('/api/work-modes')
    if (res.ok) workModes.value = await res.json()
  } catch (e) {
    console.warn('加载工作模式失败:', e)
  }
}

const showToolPicker = ref(false)

/**
 * 元工具开关。开了之后模型额外拿到四个元工具（查列表 / 查参数 / 执行 / 申请加工具），
 * 业务工具可以经 `tool.invoke` 间接执行 —— 那一步受工作模式放行策略约束。
 */
const metaTools = ref(false)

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
  if (isCreate.value) return name.value.trim().length > 0 && !saving.value
  return !!props.role && !saving.value
})

async function save(): Promise<void> {
  saving.value = true
  try {
    let saved: Role
    if (isCreate.value) {
      saved = await createRole({
        name: name.value.trim(),
        system_prompt: prompt.value,
        tools: tools.value,
        default_model_id: modelId.value ?? undefined,
        default_mode_id: modeId.value,
        meta_tools: metaTools.value,
      })
    } else {
      if (!props.role) return
      saved = await updateRole(props.role.id, {
        system_prompt: prompt.value,
        tools: tools.value,
        default_model_id: modelId.value,
        default_mode_id: modeId.value,
        meta_tools: metaTools.value,
      })
    }
    ElMessage.success(isCreate.value ? '已创建' : '已保存')
    emit('saved', saved)
    visible.value = false
  } catch (e) {
    ElMessage.error(`保存失败：${e instanceof Error ? e.message : String(e)}`)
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
          <h2>{{ isCreate ? '新建角色' : (role?.name ?? '角色设置') }}</h2>
          <button class="rs-close" @click="visible = false">✕</button>
        </header>

        <div class="rs-body">
          <div class="rs-cols">
            <div class="rs-col">
              <label class="rs-label">名称</label>
              <input v-model="name" class="rs-name" :disabled="!isCreate" placeholder="角色名称" />

              <label class="rs-label">系统提示词</label>
              <textarea v-model="prompt" class="rs-prompt" rows="18" />
            </div>

            <div class="rs-col">
              <div class="rs-col-head">
                <label class="rs-label">可用工具</label>
                <label
                  class="rs-meta-toggle"
                  title="开启后额外下发四个元工具（查列表 / 查参数 / 执行 / 申请加工具）。业务工具可以经元工具间接触达，这条路受工作模式放行策略约束。"
                >
                  <input type="checkbox" v-model="metaTools" />
                  <span>元工具</span>
                </label>
              </div>
              <div class="rs-tools">
                <div v-for="t in tools" :key="t.name" class="rs-tool">
                  <code class="rs-tool-name">{{ t.name }}</code>
                  <label class="rs-flag">
                    <input type="checkbox" :checked="t.auto_run" @change="t.auto_run = !t.auto_run" />
                    <span>{{ t.auto_run ? '自动' : '确认' }}</span>
                  </label>
                  <button class="rs-tool-del" title="移除" @click="removeTool(t.name)">✕</button>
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
                <option v-for="m in workModes" :key="m.id" :value="m.id">{{ m.name }}</option>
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
