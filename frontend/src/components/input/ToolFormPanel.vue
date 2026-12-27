<script setup lang="ts">
/**
 * 工具模式：工具名 + 参数表单。
 *
 * 表单由 JSON Forms（`@jsonforms/vue`）按工具的 JSON Schema 渲染。
 * 字段值仍走外层 `values`（草稿）+ `update-field`，不在这里再存一份。
 */
import { computed, ref, watch } from 'vue'
import { JsonForms } from '@jsonforms/vue'
import { Generate } from '@jsonforms/core'
import { elRenderers, elJsonFormsI18n } from './jsonformsRenderers'
import type { ToolSuggestion } from '@/api/quickActions'

const props = defineProps<{
  tool: ToolSuggestion
  /** 字段草稿。`__title` 是内部字段，不属于工具参数。 */
  values: Record<string, unknown>
  busy: boolean
}>()

const emit = defineEmits<{
  'update-field': [key: string, value: unknown]
  submit: [withNode: boolean]
  cancel: []
}>()

const renderers = elRenderers
const i18n = elJsonFormsI18n

const schema = computed(() => props.tool.parameters ?? {})

/** uischema 由 schema 递归生成（object / array / enum 都覆盖），不手写 scope。 */
const uischema = computed(() =>
  Generate.uiSchema(schema.value, undefined, undefined, schema.value),
)

/** 草稿里去掉内部字段，JSON Forms 只认工具参数。 */
const data = ref<Record<string, unknown>>({})

watch(
  () => props.values,
  (v) => {
    const { ...rest } = v ?? {}
    if (JSON.stringify(rest) !== JSON.stringify(data.value)) data.value = rest
  },
  { immediate: true, deep: true },
)

function onChange(ev: { data: Record<string, unknown> }): void {
  const { ...prev } = props.values ?? {}
  const next = ev.data ?? {}
  for (const k of new Set([...Object.keys(prev), ...Object.keys(next)])) {
    if (JSON.stringify(prev[k]) !== JSON.stringify(next[k])) {
      emit('update-field', k, next[k])
    }
  }
}

/** 表单控件上的键盘：焦点不在 textarea，所以这里自己接一遍。
 *  处理完 `stopPropagation`，否则冒到 `ControlPanel` 的 `handleModeKey` 会再执行一次。 */
function onFieldKey(e: KeyboardEvent): void {
  if (e.key === 'Escape') {
    e.preventDefault()
    e.stopPropagation()
    emit('cancel')
    return
  }
  if (e.key === 'Enter' && !e.shiftKey) {
    e.preventDefault()
    e.stopPropagation()
    emit('submit', e.ctrlKey || e.metaKey)
  }
}
</script>

<template>
  <div class="tool-form" @keydown="onFieldKey">
    <div class="form-head">
      <span class="form-title">{{ tool.chinese_name || tool.tool }}</span>
      <span class="form-sub">{{ tool.tool }}</span>
    </div>

    <div class="tool-form__body">
      <JsonForms
        v-model:data="data"
        :schema="schema"
        :uischema="uischema"
        :renderers="renderers"
        :i18n="i18n"
        @change="onChange"
      />
    </div>

    <div class="form-actions">
      <span class="form-hint">Enter 执行 · Ctrl+Enter 执行并存节点 · Esc 返回</span>
      <el-button size="small" :disabled="busy" @mousedown.prevent="emit('cancel')">取消</el-button>
    </div>
  </div>
</template>

<style scoped>
.tool-form { padding: 4px 0; }
.form-head {
  display: flex;
  align-items: baseline;
  gap: 8px;
  padding: 8px 12px;
  border-bottom: 1px solid var(--ds-border);
}
.form-title { font-size: 13px; color: var(--ds-text); }
.form-sub { font-size: 11px; color: var(--ds-text-dim); }
.tool-form__body {
  padding: 8px 12px 0;
}
.tool-form__body :deep(.el-form-item__label) {
  color: var(--ds-text-dim);
}
.tool-form__body :deep(.el-form-item) {
  margin-bottom: 12px;
}
.form-actions {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  padding: 8px 12px;
  border-top: 1px solid var(--ds-border);
}
.form-hint { font-size: 11px; color: var(--ds-text-dim); }
</style>
