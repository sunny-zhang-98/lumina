<script setup lang="ts">
/**
 * 策略脚本编辑器：CodeMirror 6 + Lua 语法高亮。
 * 内部不维护业务状态，值由父组件给。
 */
import { onBeforeUnmount, onMounted, ref, watch } from 'vue'
import { EditorView, basicSetup } from 'codemirror'
import { EditorState } from '@codemirror/state'
import { StreamLanguage } from '@codemirror/language'
import { lua } from '@codemirror/legacy-modes/mode/lua'

const props = defineProps<{ modelValue: string }>()
const emit = defineEmits<{ 'update:modelValue': [v: string] }>()

const host = ref<HTMLDivElement>()
let view: EditorView | null = null
let syncing = false

onMounted(() => {
  view = new EditorView({
    parent: host.value!,
    state: EditorState.create({
      doc: props.modelValue,
      extensions: [
        basicSetup,
        StreamLanguage.define(lua),
        EditorView.updateListener.of((u) => {
          if (!u.docChanged || syncing) return
          emit('update:modelValue', u.state.doc.toString())
        }),
      ],
    }),
  })
})

// 外部值变化时同步进编辑器，避免光标跳动
watch(
  () => props.modelValue,
  (v) => {
    if (!view || v === view.state.doc.toString()) return
    syncing = true
    view.dispatch({ changes: { from: 0, to: view.state.doc.length, insert: v } })
    syncing = false
  },
)

onBeforeUnmount(() => view?.destroy())
</script>

<template>
  <div ref="host" class="lua-editor"></div>
</template>

<style scoped>
.lua-editor {
  border: 1px solid var(--ds-border);
  border-radius: 8px;
  background: var(--ds-surface-2);
  overflow: hidden;
}
.lua-editor :deep(.cm-editor) {
  font-size: 12.5px;
  background: transparent;
}
.lua-editor :deep(.cm-editor.cm-focused) {
  outline: none;
}
.lua-editor :deep(.cm-scroller) {
  font-family: ui-monospace, SFMono-Regular, Menlo, monospace;
  line-height: 1.55;
  max-height: 320px;
}
.lua-editor :deep(.cm-content) {
  color: var(--ds-text);
}
</style>
