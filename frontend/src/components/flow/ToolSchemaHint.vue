<script setup lang="ts">
/**
 * 工具参数 Schema 速查面板。
 *
 * 放在「调工具」节点的参数输入框旁边：写参数时不用来回切页面去看这个工具要什么。
 * 它**只读**，不提供「填进参数框」之类的联动 —— 参数是流程作者写死的，
 * 顺手补全反而容易盖掉他已经写好的东西。
 */
import { computed } from 'vue'
import type { ToolDef } from '@/api/chat'

const props = defineProps<{
  /** 当前选中的工具定义。null = 还没选工具。 */
  tool: ToolDef | null
}>()

/** Schema 里的字段行。按 `properties` 的声明顺序铺。 */
const fields = computed(() => {
  const p = props.tool?.parameters?.properties ?? {}
  const required = new Set(props.tool?.parameters?.required ?? [])
  return Object.entries(p).map(([name, s]) => {
    // `type` 允许是数组联合类型（如 `["string","null"]`），拼起来显示。
    const ty = Array.isArray(s.type) ? s.type.join(' | ') : (s.type ?? 'any')
    const items = s.items?.type ? `<${s.items.type}>` : ''
    return {
      name,
      type: `${ty}${items}`,
      required: required.has(name),
      enum: s.enum?.length ? s.enum.map(String).join(' / ') : '',
      description: s.description ?? '',
    }
  })
})

/** 原始 schema 文本，供「看全貌」时展开。 */
const raw = computed(() =>
  props.tool?.parameters ? JSON.stringify(props.tool.parameters, null, 2) : '',
)
</script>

<template>
  <div class="tool-schema">
    <div class="schema-head">
      <span class="schema-title">参数说明</span>
      <span v-if="tool" class="schema-tool">{{ tool.name }}</span>
    </div>

    <p v-if="!tool" class="schema-hint">先选一个工具，这里会列出它要哪些参数。</p>
    <p v-else-if="!fields.length" class="schema-hint">这个工具不需要参数。</p>

    <template v-else>
      <p v-if="tool.description" class="schema-desc">{{ tool.description }}</p>
      <ul class="schema-fields">
        <li v-for="f in fields" :key="f.name">
          <span class="f-name">{{ f.name }}</span>
          <span class="f-type">{{ f.type }}</span>
          <span v-if="f.required" class="f-req" title="必填">*</span>
          <div v-if="f.enum" class="f-enum">可选值：{{ f.enum }}</div>
          <div v-if="f.description" class="f-desc">{{ f.description }}</div>
        </li>
      </ul>
      <details class="schema-raw">
        <summary>原始 JSON Schema</summary>
        <pre>{{ raw }}</pre>
      </details>
    </template>
  </div>
</template>

<style scoped>
.tool-schema {
  border: 1px solid var(--ds-border);
  border-radius: 6px;
  background: #fafafa;
  padding: 8px 10px;
  font-size: 12px;
  max-height: 340px;
  overflow: auto;
}
.schema-head {
  display: flex;
  align-items: baseline;
  gap: 6px;
  margin-bottom: 6px;
}
.schema-title {
  font-weight: 600;
  color: var(--ds-text);
}
.schema-tool {
  font-family: ui-monospace, monospace;
  color: var(--ds-primary);
}
.schema-hint,
.schema-desc {
  color: var(--ds-text-soft);
  margin: 4px 0;
  white-space: pre-wrap;
}
.schema-fields {
  list-style: none;
  margin: 0;
  padding: 0;
}
.schema-fields li {
  padding: 5px 0;
  border-top: 1px dashed #e5e7eb;
}
.f-name {
  font-family: ui-monospace, monospace;
  font-weight: 600;
  color: var(--ds-text-strong);
}
.f-type {
  margin-left: 6px;
  color: var(--ds-text-soft);
  font-family: ui-monospace, monospace;
}
.f-req {
  margin-left: 4px;
  color: var(--ds-danger);
  font-weight: 700;
}
.f-enum {
  color: var(--ds-warning);
  margin-top: 2px;
}
.f-desc {
  color: #6b7280;
  margin-top: 2px;
  white-space: pre-wrap;
}
.schema-raw {
  margin-top: 6px;
}
.schema-raw summary {
  cursor: pointer;
  color: #6b7280;
}
.schema-raw pre {
  margin: 4px 0 0;
  max-height: 180px;
  overflow: auto;
  background: var(--ds-surface-2);
  border: 1px solid #e5e7eb;
  border-radius: 4px;
  padding: 6px;
  font-size: 11px;
}
</style>
