<script setup lang="ts">
/**
 * 「调用工具」节点的 config 表单。
 *
 * 对应后端 `tool_call` 的 config：`{ tool, params }`。
 * 选工具后按该工具的 JSON Schema 用 JSON Forms 渲染参数表单，
 * 数据仍存在 `paramsText`（JSON 文本），以便外层统一序列化。
 */
import { computed, ref, watch } from 'vue'
import { JsonForms } from '@jsonforms/vue'
import { Generate } from '@jsonforms/core'
import { elRenderers, elJsonFormsI18n } from '@/components/input/jsonformsRenderers'
import { useChatSession } from '@/stores/session'

export interface ToolCallForm {
  tool: string
  paramsText: string
}

const form = defineModel<ToolCallForm>({ required: true })

const session = useChatSession()

const selected = computed(() => session.allTools.find((t) => t.name === form.value.tool) ?? null)

const schema = computed(() => (selected.value?.parameters as Record<string, unknown>) ?? {})
const uischema = computed(() =>
  Generate.uiSchema(schema.value, undefined, undefined, schema.value),
)

/** JSON Forms 的数据：从 paramsText 解析，改动回写 paramsText。 */
const data = ref<Record<string, unknown>>({})

watch(
  () => form.value.paramsText,
  (txt) => {
    try {
      const parsed = txt.trim() ? JSON.parse(txt) : {}
      if (JSON.stringify(parsed) !== JSON.stringify(data.value)) {
        data.value = parsed && typeof parsed === 'object' ? parsed : {}
      }
    } catch {
      /* 非法 JSON 时不动 data，用户还在手输中间态 */
    }
  },
  { immediate: true },
)

function onChange(ev: { data?: Record<string, unknown> }): void {
  const next = ev.data ?? {}
  form.value.paramsText = JSON.stringify(next, null, 2)
}
</script>

<template>
  <div class="tcf-root">
    <div class="tcf-row">
      <label class="tcf-label">工具</label>
      <el-select v-model="form.tool" filterable clearable placeholder="选择工具" class="tcf-select">
        <el-option
          v-for="t in session.allTools"
          :key="t.name"
          :label="t.chinese_name ? `${t.chinese_name}（${t.name}）` : t.name"
          :value="t.name"
        />
      </el-select>
    </div>

    <div class="tcf-row">
      <label class="tcf-label">参数</label>
      <div class="tcf-params">
        <JsonForms
          v-if="selected && Object.keys(schema).length"
          v-model:data="data"
          :schema="schema"
          :uischema="uischema"
          :renderers="elRenderers"
          :i18n="elJsonFormsI18n"
          @change="onChange"
        />
        <textarea
          v-else
          v-model="form.paramsText"
          class="tcf-textarea"
          rows="6"
          spellcheck="false"
          placeholder="{}"
        />
      </div>
    </div>

    <p class="tcf-hint">固定参数跑一次工具，不问审批、不起模型循环。</p>
  </div>
</template>

<style scoped>
.tcf-root {
  display: flex;
  flex-direction: column;
  gap: 8px;
}

.tcf-row {
  display: flex;
  align-items: flex-start;
  gap: 8px;
}

.tcf-label {
  flex: 0 0 64px;
  padding-top: 5px;
  font-size: 0.78rem;
  color: var(--ds-text-dim);
}

.tcf-select {
  flex: 1;
  min-width: 0;
}

.tcf-params {
  flex: 1;
  min-width: 0;
}

.tcf-textarea {
  width: 100%;
  box-sizing: border-box;
  padding: 5px 8px;
  border: 1px solid var(--ds-border);
  border-radius: var(--ds-r-sm);
  background: var(--ds-surface);
  color: var(--ds-text);
  resize: vertical;
  font-family: var(--ds-font-mono);
  font-size: 0.78rem;
  line-height: 1.5;
}

.tcf-params :deep(.el-form-item__label) {
  color: var(--ds-text-dim);
}

.tcf-params :deep(.el-form-item) {
  margin-bottom: 10px;
}

.tcf-hint {
  margin: 0;
  font-size: 0.75rem;
  color: var(--ds-text-dim);
}
</style>
