<script setup lang="ts">
/**
 * 工作模式编辑弹窗 —— 编辑**一个**模式的名称与工具放行策略。
 *
 * 以前没有任何地方能改模式本体：流图里的「切模式」节点只有一个下拉选模式，
 * 想改它得去别处（而别处并不存在）。所以把编辑器做成独立组件，谁能拿到
 * mode_id 谁就能就地打开它。
 *
 * `tool_auto_run`：`{ 工具名: bool }`。缺省的工具 = **未授权**，不做默认放行。
 */
import { computed, ref, watch } from 'vue'
import { ElMessage } from 'element-plus'
import { ElDialog } from 'element-plus'
import 'element-plus/es/components/dialog/style/css'
import type { ToolDef } from '@/api/chat'
import ToolPickerModal from '@/components/ToolPickerModal.vue'
import PolicyDialog from '@/components/policy/PolicyDialog.vue'

interface WorkMode {
  id: string
  name: string
  tool_auto_run: Record<string, boolean>
  tool_policies: Record<string, string[]>
}

const props = defineProps<{
  modelValue: boolean
  /** 要编辑的模式 id；null = 弹窗关闭或无内容。 */
  modeId: string | null
  allTools: ToolDef[]
}>()

const emit = defineEmits<{
  'update:modelValue': [v: boolean]
  /** 保存成功：带上最新的模式，调用方可以直接回填下拉。 */
  saved: [mode: WorkMode]
}>()

const visible = computed({
  get: () => props.modelValue,
  set: v => emit('update:modelValue', v),
})

const name = ref('')
const autoRun = ref<Record<string, boolean>>({})
const loading = ref(false)
const saving = ref(false)

/** 已授权的工具名，按名字排序后展示。 */
const selected = computed(() => Object.keys(autoRun.value).sort())

/**
 * 这个工具此刻是否在线。
 *
 * `allTools` 来自 `/api/tools`，只有在线工具在里面 —— 插件下线时后端会把它的
 * 工具从注册表摘掉。所以「模式里有、工具表里没有」= 提供它的插件已经断了。
 */
const onlineNames = computed(() => new Set(props.allTools.map(t => t.name)))
function isOffline(n: string): boolean {
  return !onlineNames.value.has(n)
}

/** `{ 工具名: [策略id] }`，模式级的策略绑定。 */
const toolPolicies = ref<Record<string, string[]>>({})

/** 正在编辑策略的工具名；null = 策略弹窗关闭。 */
const policyTool = ref<string | null>(null)

function policyIdsOf(n: string): string[] {
  return toolPolicies.value[n] ?? []
}

/** 策略弹窗保存：写回该工具的策略 id 列表。 */
function onPolicySave(ids: string[]): void {
  const n = policyTool.value
  if (!n) return
  const next = { ...toolPolicies.value }
  if (ids.length) next[n] = ids
  else delete next[n]
  toolPolicies.value = next
  policyTool.value = null
}

/** 工具选择弹窗：和角色那边同一个组件，能搜索、能按服务分组。 */
const showToolPicker = ref(false)

function openToolPicker(): void {
  showToolPicker.value = true
}

/** 从选择器里挑中一个工具：加进放行表，默认自动运行。 */
function addToolByName(n: string): void {
  if (!n || n in autoRun.value) return
  autoRun.value = { ...autoRun.value, [n]: true }
}

function removeTool(n: string): void {
  const next = { ...autoRun.value }
  delete next[n]
  autoRun.value = next
}

watch(
  () => [props.modelValue, props.modeId] as const,
  async ([open, id]) => {
    if (!open || !id) return
    loading.value = true
    try {
      const res = await fetch(`/api/work-modes/${id}`)
      if (!res.ok) throw new Error(await res.text())
      const m: WorkMode = await res.json()
      name.value = m.name
      autoRun.value = { ...(m.tool_auto_run ?? {}) }
      toolPolicies.value = { ...(m.tool_policies ?? {}) }
    } catch (e) {
      ElMessage.error(`加载工作模式失败：${e instanceof Error ? e.message : String(e)}`)
    } finally {
      loading.value = false
    }
  },
  { immediate: true },
)

async function save(): Promise<void> {
  if (!props.modeId) return
  if (!name.value.trim()) {
    ElMessage.warning('名称不能为空')
    return
  }
  saving.value = true
  try {
    const res = await fetch(`/api/work-modes/${props.modeId}`, {
      method: 'PUT',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({
        name: name.value.trim(),
        tool_auto_run: autoRun.value,
        tool_policies: toolPolicies.value,
      }),
    })
    if (!res.ok) throw new Error(await res.text())
    const m: WorkMode = await res.json()
    ElMessage.success('已保存')
    emit('saved', m)
    visible.value = false
  } catch (e) {
    ElMessage.error(`保存失败：${e instanceof Error ? e.message : String(e)}`)
  } finally {
    saving.value = false
  }
}
</script>

<template>
  <ElDialog
    v-model="visible"
    title="编辑工作模式"
    width="560px"
    top="6vh"
    append-to-body
    destroy-on-close
    class="wm-dialog"
  >
    <div class="wm-body">
      <label class="wm-label">名称</label>
      <input v-model="name" class="wm-input" :disabled="loading" />

      <label class="wm-label">
        放行的工具
        <span class="wm-tip">未在此列出的工具，元工具间接调用一律拒绝</span>
      </label>
      <div class="wm-tools">
        <div
          v-for="n in selected"
          :key="n"
          :class="['wm-tool', { auto: autoRun[n] }]"
        >
          <button class="wm-tool-del" title="移除" @click="removeTool(n)">✕</button>
          <code class="wm-tool-name">{{ n }}</code>
          <span v-if="isOffline(n)" class="wm-tool-offline">离线</span>
          <button
            class="btn btn-xs"
            :class="{ 'btn-primary': policyIdsOf(n).length > 0 }"
            :title="`策略 ${policyIdsOf(n).length} 条`"
            @click="policyTool = n"
          >策略{{ policyIdsOf(n).length || '' }}</button>          <label class="wm-toggle" :title="autoRun[n] ? '自动运行' : '需要确认'">
            <input
              type="checkbox"
              :checked="autoRun[n]"
              @change="autoRun = { ...autoRun, [n]: !autoRun[n] }"
            />
            <span class="wm-slider"></span>
          </label>
        </div>
        <div v-if="selected.length === 0" class="wm-hint">还没有放行任何工具。</div>
        <button class="wm-add" @click="openToolPicker">＋ 添加工具</button>
      </div>
    </div>

    <template #footer>
      <button class="wm-btn" @click="visible = false">取消</button>
      <button class="wm-btn primary" :disabled="saving || loading" @click="save">
        {{ saving ? '保存中…' : '保存' }}
      </button>
    </template>
  </ElDialog>

  <ToolPickerModal
    v-model:visible="showToolPicker"
    :allTools="allTools ?? []"
    :existing="selected"
    @pick="addToolByName"
  />

  <PolicyDialog
    :visible="policyTool !== null"
    :tool-name="policyTool ?? ''"
    :policy-ids="policyTool ? policyIdsOf(policyTool) : []"
    @close="policyTool = null"
    @save="onPolicySave"
  />
</template>

<style scoped>
.wm-body {
  display: flex;
  flex-direction: column;
  gap: 8px;
}
.wm-label {
  font-size: 0.78rem;
  color: var(--ds-text-soft);
  text-transform: uppercase;
  letter-spacing: 0.04em;
}
.wm-tip {
  margin-left: 6px;
  text-transform: none;
  letter-spacing: 0;
  color: var(--ds-text-dim);
}
.wm-input {
  width: 100%;
  padding: 7px 10px;
  border: 1px solid var(--ds-border);
  border-radius: var(--ds-r-sm);
  background: var(--ds-input-bg);
  color: var(--ds-text-strong);
  font-size: 0.85rem;
  font-family: inherit;
  box-sizing: border-box;
}
.wm-tools {
  display: flex;
  flex-direction: column;
  gap: 6px;
  max-height: 320px;
  overflow-y: auto;
}
/* 左侧色条区分运行方式：绿=自动，黄=需确认（与角色面板同一套口径） */
.wm-tool {
  display: flex;
  align-items: center;
  gap: 8px;
  padding: 8px 10px;
  background: var(--ds-surface);
  border: 1px solid var(--ds-border);
  border-radius: var(--ds-r-sm);
}
.wm-tool.auto {
  border-left: 3px solid var(--ds-success);
}
.wm-tool:not(.auto) {
  border-left: 3px solid var(--ds-warning);
}
.wm-tool-name {
  flex: 1;
  min-width: 0;
  font-size: 0.82rem;
  font-family: var(--ds-font-mono);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.wm-tool-offline {
  flex-shrink: 0;
  font-size: 0.7rem;
  line-height: 1;
  padding: 2px 5px;
  border-radius: var(--ds-r-sm);
  color: var(--ds-warning);
  border: 1px solid currentColor;
}
.wm-tool-del {
  border: none;
  background: none;
  color: var(--ds-text-dim);
  cursor: pointer;
  padding: 0 2px;
  flex-shrink: 0;
}
.wm-tool-del:hover {
  color: var(--ds-danger);
}
/* 开关滑块 */
.wm-toggle {
  position: relative;
  width: 36px;
  height: 20px;
  flex-shrink: 0;
}
.wm-toggle input {
  opacity: 0;
  width: 0;
  height: 0;
}
.wm-slider {
  position: absolute;
  cursor: pointer;
  inset: 0;
  background: var(--ds-border-strong);
  border-radius: var(--ds-r-md);
  transition: 0.2s;
}
.wm-slider::before {
  content: '';
  position: absolute;
  height: 16px;
  width: 16px;
  left: 2px;
  bottom: 2px;
  background: var(--ds-surface);
  border-radius: 50%;
  transition: 0.2s;
}
.wm-toggle input:checked + .wm-slider {
  background: var(--ds-success);
}
.wm-toggle input:checked + .wm-slider::before {
  transform: translateX(16px);
}
.wm-hint {
  font-size: 0.8rem;
  color: var(--ds-text-dim);
}
.wm-add {
  padding: 8px 10px;
  border: 1px dashed var(--ds-border-strong);
  border-radius: var(--ds-r-sm);
  background: none;
  color: var(--ds-text-soft);
  font-size: 0.82rem;
  cursor: pointer;
  font-family: inherit;
}
.wm-add:hover {
  border-color: var(--ds-primary);
  color: var(--ds-primary);
}
.wm-btn {
  padding: 7px 12px;
  border: 1px solid var(--ds-border-strong);
  border-radius: var(--ds-r-sm);
  background: var(--ds-surface);
  color: var(--ds-text);
  font-size: 0.82rem;
  cursor: pointer;
}
.wm-btn:disabled {
  opacity: 0.5;
  cursor: not-allowed;
}
.wm-btn.primary {
  border-color: var(--ds-primary);
  background: var(--ds-primary);
  color: #fff;
}
</style>
