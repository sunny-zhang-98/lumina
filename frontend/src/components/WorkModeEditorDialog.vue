<script setup lang="ts">
/**
 * 工作模式编辑弹窗 —— 编辑**一个**模式的名称与工具放行策略。
 *
 * **不再发请求**：模式现在住在 `sop.yaml` 的 `modes` 里，整份 SOP 由画布
 * 统一保存。这里改的是父组件传进来的副本，点「保存」通过 `saved` 事件交回去，
 * 由 `useSopDraft` 合进草稿。
 *
 * `auto_run`：`{ 工具名: bool }`。没列出的工具 = **未授权**，不做默认放行。
 * `policies`：`{ 工具名: [策略名] }`，引用 SOP 顶层 `policies` 库。
 */
import { computed, ref, watch } from 'vue'
import { ElMessage } from 'element-plus'
import { ElDialog } from 'element-plus'
import 'element-plus/es/components/dialog/style/css'
import type { ModeDef } from '@/api/flow'
import { useChatSession } from '@/stores/session'
import { patchSopMode, patchSopPolicies } from '@/api/flow'
import ToolPickerModal from '@/components/ToolPickerModal.vue'
import SopPolicyDialog from '@/components/policy/SopPolicyDialog.vue'

const props = defineProps<{
  modelValue: boolean
  /** 要编辑的模式 id（`spec.modes` 的 key）。 */
  modeId: string | null
  /** 该模式的当前定义。由父组件从草稿里取。 */
  mode: ModeDef | null
  /** SOP 顶层的策略库。策略弹窗要拿它列可选策略。 */
  policies?: Record<string, import('@/api/flow').PolicyDef>
  /**
   * 传了它就**自己保存**：调 `PATCH /api/sops/{sopName}/modes/{modeId}`，
   * 只改这一个模式。
   *
   * 不传 = 老的协作方式（改副本、`saved` 事件交回，由 `useSopDraft` 合进草稿），
   * 画布那边就是这么用的 —— 它手上有整份草稿，统一保存。
   *
   * 两种情况都说得通：调用方有多少上下文，就选哪种。
   */
  sopName?: string
}>()

/** 工具表（判断「这个模式里的工具还在不在线」）—— 归 store。 */
const session = useChatSession()

const emit = defineEmits<{
  'update:modelValue': [v: boolean]
  /** 保存：交回改动，父组件负责合进草稿。 */
  saved: []
  /** 策略库本身的改动（新建 / 删除策略），父组件据此更新草稿。 */
  'update:policies': [policies: Record<string, import('@/api/flow').PolicyDef>]
}>()

const visible = computed({
  get: () => props.modelValue,
  set: v => emit('update:modelValue', v),
})

const name = ref('')
const autoRun = ref<Record<string, boolean>>({})
const toolPolicies = ref<Record<string, string[]>>({})

/** 已授权的工具名，按名字排序后展示。 */
const selected = computed(() => Object.keys(autoRun.value).sort())

/**
 * 这个工具此刻是否在线。
 *
 * `allTools` 来自 `/api/tools`，只有在线工具在里面 —— 插件下线时后端会把它的
 * 工具从注册表摘掉。所以「模式里有、工具表里没有」= 提供它的插件已经断了。
 */
const onlineNames = computed(() => new Set(session.allTools.map(t => t.name)))
function isOffline(n: string): boolean {
  return !onlineNames.value.has(n)
}

/** 正在编辑策略的工具名；null = 策略弹窗关闭。 */
const policyTool = ref<string | null>(null)

/**
 * 策略库（顶层 `policies`）的待落盘副本。
 *
 * `SopPolicyDialog` 改的是**顶层策略库**（`spec.policies`：策略名 → 定义），
 * 而本弹窗的「保存」走 `patchSopMode` 只改 `modes[id]` —— 不带顶层库。
 * 所以要把库的改动先收在这里，保存时再一起 `patchSopPolicies` 落盘。
 *
 * `null` = 从没动过策略库，保存时不发那个请求。
 */
const policiesDraft = ref<Record<string, import('@/api/flow').PolicyDef> | null>(null)

function policyNamesOf(n: string): string[] {
  return toolPolicies.value[n] ?? []
}

/** 策略弹窗保存：写回该工具的策略**名**列表。 */
function onPolicySave(names: string[]): void {
  const n = policyTool.value
  if (!n) return
  const next = { ...toolPolicies.value }
  if (names.length) next[n] = names
  else delete next[n]
  toolPolicies.value = next
  policyTool.value = null
}

/**
 * 策略弹窗改了顶层策略库。
 *
 * 两种模式（见 `sopName` 的说明）分岔：
 * - 自己保存（`sopName` 有值）：收进 `policiesDraft`，等「保存」时一起落盘；
 * - 交回父组件（无 `sopName`）：直接把改动往上抛，由父组件合进草稿。
 */
function onPoliciesUpdated(p: Record<string, import('@/api/flow').PolicyDef>): void {
  if (props.sopName) {
    policiesDraft.value = p
  } else {
    emit('update:policies', p)
  }
}

/** 工具选择弹窗。 */
const showToolPicker = ref(false)

/** 从选择器里挑中一个工具：加进放行表，默认自动运行。 */
function addToolByName(n: string): void {
  if (!n || n in autoRun.value) return
  autoRun.value = { ...autoRun.value, [n]: true }
}

function removeTool(n: string): void {
  const next = { ...autoRun.value }
  delete next[n]
  autoRun.value = next
  // 工具都不放行了，挂在它上面的策略绑定也该一起清掉。
  const bp = { ...toolPolicies.value }
  delete bp[n]
  toolPolicies.value = bp
}

watch(
  () => [props.modelValue, props.modeId, props.mode] as const,
  ([open, , m]) => {
    if (!open || !m) return
    name.value = m.name
    autoRun.value = { ...m.auto_run }
    toolPolicies.value = { ...m.policies }
    // 每次打开都从当前 props 重读 —— 上次未提交的策略库改动不能留到下个模式上。
    policiesDraft.value = null
  },
  { immediate: true },
)

/** 保存中：按钮置灰，防连点造成两次写入。 */
const saving = ref(false)
/** 上一次保存的错误。弹窗里留着，不让用户白丢一屏改动。 */
const saveError = ref('')

async function save(): Promise<void> {
  if (!props.modeId) return
  if (!name.value.trim()) {
    ElMessage.warning('名称不能为空')
    return
  }

  // 有 `sopName` = 自己保存。只发**改动的那几项**，后端按字段合并，
  // 不会把没传的字段冲成默认值。
  if (props.sopName) {
    const cur = props.mode
    const patch: import('@/api/flow').SopModePatch = {
      name: name.value.trim(),
      auto_run: autoRun.value,
      policies: toolPolicies.value,
    }
    // 值没变就别传 —— 少写一个字段就少一分「意外覆盖」的机会。
    if (cur && JSON.stringify(cur.auto_run ?? {}) === JSON.stringify(autoRun.value)) {
      delete patch.auto_run
    }
    if (cur && JSON.stringify(cur.policies ?? {}) === JSON.stringify(toolPolicies.value)) {
      delete patch.policies
    }

    saving.value = true
    saveError.value = ''
    try {
      // 策略库（顶层 `policies`）有改动就先落盘 —— `patchSopMode` 只管
      // `modes[id]`，不带顶层库。顺序：先库、后模式，因为 `patchSopMode`
      // 的校验会检查「模式引用的策略名必须在新库里」。
      if (policiesDraft.value) {
        await patchSopPolicies(props.sopName, policiesDraft.value, null)
        policiesDraft.value = null
      }
      await patchSopMode(props.sopName, props.modeId, patch, null)
      emit('saved')
      visible.value = false
    } catch (e) {
      saveError.value = e instanceof Error ? e.message : String(e)
    } finally {
      saving.value = false
    }
    return
  }

  // 没有 `sopName`：改的是父组件给的副本，交回去由它保存。
  emit('saved')
  visible.value = false
}

/** 父组件保存时需要的改动。 */
function snapshot(): {
  name: string
  auto_run: Record<string, boolean>
  policies: Record<string, string[]>
} {
  return {
    name: name.value.trim(),
    auto_run: autoRun.value,
    policies: toolPolicies.value,
  }
}

defineExpose({ snapshot })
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
      <input v-model="name" class="wm-input" />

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
          <button class="wm-tool-del" title="移除" @click="removeTool(n)"><Icon name="close" :size="12" /></button>
          <code class="wm-tool-name">{{ n }}</code>
          <span v-if="isOffline(n)" class="wm-tool-offline">离线</span>
          <button
            class="btn btn-xs"
            :class="{ 'btn-primary': policyNamesOf(n).length > 0 }"
            :title="`策略 ${policyNamesOf(n).length} 条`"
            @click="policyTool = n"
          >策略{{ policyNamesOf(n).length || '' }}</button>
          <label class="wm-toggle" :title="autoRun[n] ? '自动运行' : '需要确认'">
            <input
              type="checkbox"
              :checked="autoRun[n]"
              @change="autoRun = { ...autoRun, [n]: !autoRun[n] }"
            />
            <span class="wm-slider"></span>
          </label>
        </div>
        <div v-if="selected.length === 0" class="wm-hint">还没有放行任何工具。</div>
        <button class="wm-add" @click="showToolPicker = true">＋ 添加工具</button>
      </div>
    </div>

    <template #footer>
      <!-- 保存失败的原因留在弹窗里：关掉就找不回来了 -->
      <div v-if="saveError" class="wm-error">{{ saveError }}</div>
      <button class="wm-btn" :disabled="saving" @click="visible = false">取消</button>
      <button class="wm-btn primary" :disabled="saving" @click="save">
        {{ saving ? '保存中…' : '保存' }}
      </button>
    </template>
  </ElDialog>

  <ToolPickerModal
    v-model:visible="showToolPicker"
    :existing="selected"
    @pick="addToolByName"
  />

  <SopPolicyDialog
    :visible="policyTool !== null"
    :tool-name="policyTool ?? ''"
    :bound-names="policyTool ? policyNamesOf(policyTool) : []"
    :policies="policies ?? {}"
    @close="policyTool = null"
    @save="onPolicySave"
    @update:policies="onPoliciesUpdated"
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
.wm-error {
  flex: 1;
  margin-right: auto;
  color: var(--ds-danger, #e5484d);
  font-size: 12px;
  text-align: left;
  white-space: pre-wrap;
}
.wm-btn.primary {
  border-color: var(--ds-primary);
  background: var(--ds-primary);
  color: #fff;
}
</style>
