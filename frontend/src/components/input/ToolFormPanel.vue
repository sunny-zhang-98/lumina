<script setup lang="ts">
/**
 * 工具模式：工具名 + 参数表单。
 *
 * schema 转表单用 Element Plus 的 `el-form` / `el-form-item` + 对应控件，
 * 不自己写样式。
 */
import { computed } from 'vue'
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

interface FieldDef {
  key: string
  label: string
  type: string
  required: boolean
  description: string
  enum?: string[]
}

const fields = computed<FieldDef[]>(() => {
  const schema = props.tool.parameters ?? {}
  const propsObj = (schema.properties ?? {}) as Record<string, Record<string, unknown>>
  const required = (schema.required ?? []) as string[]
  return Object.entries(propsObj).map(([key, def]) => ({
    key,
    label: key,
    type: typeof def.type === 'string' ? def.type : 'json',
    required: required.includes(key),
    description: typeof def.description === 'string' ? def.description : '',
    enum: Array.isArray(def.enum) ? (def.enum as string[]) : undefined,
  }))
})

/** 取一个字段的「显示值」：json 用格式化字符串，其他按原样。 */
function displayOf(key: string): string | number | undefined {
  const v = props.values[key]
  if (v === undefined || v === null) return undefined
  if (typeof v === 'number') return v
  if (typeof v === 'string') return v
  if (typeof v === 'boolean') return v
  return JSON.stringify(v, null, 2)
}

function onText(key: string, type: string, raw: string): void {
  let v: unknown = raw
  if (type === 'json') {
    try {
      v = JSON.parse(raw)
    } catch {
      v = raw
    }
  }
  emit('update-field', key, v)
}

function onNumber(key: string, raw: number | undefined): void {
  emit('update-field', key, raw === undefined || Number.isNaN(raw) ? undefined : raw)
}

function onBoolean(key: string, raw: string | number | boolean): void {
  emit('update-field', key, Boolean(raw))
}

function onEnum(key: string, raw: string): void {
  emit('update-field', key, raw)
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

    <el-form label-position="top" size="small" class="tool-form__body">
      <el-form-item
        v-for="f in fields"
        :key="f.key"
        :label="f.label"
        :required="f.required"
      >
        <el-input-number
          v-if="f.type === 'number' || f.type === 'integer'"
          :model-value="typeof values[f.key] === 'number' ? (values[f.key] as number) : undefined"
          controls-position="right"
          style="width: 100%"
          @update:model-value="onNumber(f.key, $event)"
        />
        <el-switch
          v-else-if="f.type === 'boolean'"
          :model-value="Boolean(values[f.key])"
          @update:model-value="onBoolean(f.key, $event)"
        />
        <el-select
          v-else-if="f.enum"
          :model-value="(values[f.key] as string) ?? ''"
          style="width: 100%"
          @update:model-value="onEnum(f.key, String($event))"
        >
          <el-option v-for="opt in f.enum" :key="opt" :label="opt" :value="opt" />
        </el-select>
        <el-input
          v-else-if="f.type === 'json'"
          type="textarea"
          :rows="2"
          :model-value="displayOf(f.key) as string | undefined"
          @update:model-value="onText(f.key, 'json', $event)"
        />
        <el-input
          v-else
          :model-value="displayOf(f.key) as string | undefined"
          @update:model-value="onText(f.key, 'string', $event)"
        />
        <div v-if="f.description" class="desc">{{ f.description }}</div>
      </el-form-item>
    </el-form>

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
.tool-form__body :deep(.el-form-item) {
  margin-bottom: 12px;
}
.tool-form__body :deep(.el-form-item__label) {
  padding-bottom: 2px;
  line-height: 1.4;
}
.desc {
  font-size: 11px;
  color: var(--ds-text-dim);
  line-height: 1.4;
  margin-top: 2px;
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
