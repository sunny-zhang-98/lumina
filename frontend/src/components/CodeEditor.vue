<script setup lang="ts">
/**
 * 通用代码编辑器：CodeMirror 6，按 `lang` 选语法高亮。
 * 内部不维护业务状态，值由父组件给。
 */
import { onBeforeUnmount, onMounted, ref, watch } from 'vue'
import { EditorView, basicSetup } from 'codemirror'
import { EditorState } from '@codemirror/state'
import { StreamLanguage } from '@codemirror/language'
import { lua } from '@codemirror/legacy-modes/mode/lua'
import { json, javascript } from '@codemirror/legacy-modes/mode/javascript'
import { html } from '@codemirror/legacy-modes/mode/xml'

const props = withDefaults(
  defineProps<{
    modelValue: string
    lang?: 'lua' | 'json' | 'js' | 'html'
    maxHeight?: number
    /** 编辑器最小高度。默认 360 适合整块编辑；嵌在弹窗左右布局里时传小一点。 */
    minHeight?: number
  }>(),
  { lang: 'lua', maxHeight: 320, minHeight: 360 },
)
const emit = defineEmits<{ 'update:modelValue': [v: string] }>()

const host = ref<HTMLDivElement>()
let view: EditorView | null = null
let syncing = false

function languageExt() {
  switch (props.lang) {
    case 'json':
      return StreamLanguage.define(json)
    case 'js':
      return StreamLanguage.define(javascript)
    case 'html':
      return StreamLanguage.define(html)
    default:
      return StreamLanguage.define(lua)
  }
}

onMounted(() => {
  view = new EditorView({
    parent: host.value!,
    state: EditorState.create({
      doc: props.modelValue,
      extensions: [
        basicSetup,
        languageExt(),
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
  <div
    ref="host"
    class="code-editor"
    :style="{ '--cm-max-height': maxHeight + 'px', '--cm-min-height': minHeight + 'px' }"
  ></div>
</template>

<style scoped>
.code-editor {
  border: 1px solid var(--ds-border);
  border-radius: 8px;
  background: var(--ds-surface-2);
  overflow: hidden;
}
.code-editor :deep(.cm-editor) {
  font-size: 12.5px;
  background: transparent;
}
.code-editor :deep(.cm-editor.cm-focused) {
  outline: none;
}
.code-editor :deep(.cm-scroller) {
  font-family: ui-monospace, SFMono-Regular, Menlo, monospace;
  line-height: 1.55;
  max-height: var(--cm-max-height);
  min-height: var(--cm-min-height);
}
.code-editor :deep(.cm-content) {
  color: var(--ds-text);
}
</style>
