<script setup lang="ts">
/**
 * 情景模式（scene）管理页 —— v2 SOP 的脑区列表 + 编辑器。
 *
 * 先用 JSON 编辑保住完整性：scene 结构在 Rust 侧强校验，画布编辑器后续再补。
 */
import { onMounted, ref } from 'vue'
import {
  deleteScene,
  getScene,
  listScenes,
  listSopsV2,
  putScene,
  type SceneMetaV2,
  type SceneSopMetaV2,
  type SceneSpecV2,
} from '@/api/v2'

const sops = ref<SceneSopMetaV2[]>([])
const sopName = ref('')
const scenes = ref<SceneMetaV2[]>([])
const sceneName = ref('')
const editorText = ref('')
const error = ref('')
const saved = ref(false)

function emptySpec(name: string): SceneSpecV2 {
  return {
    apiVersion: 2,
    name,
    title: null,
    persona: null,
    uses: { tools: [], policies: [] },
    tools: {},
    entry: crypto.randomUUID(),
    steps: [],
  }
}

async function loadSops(): Promise<void> {
  sops.value = await listSopsV2()
  if (sops.value.length > 0 && !sopName.value) sopName.value = sops.value[0]!.name
  if (sopName.value) await loadScenes()
}

async function loadScenes(): Promise<void> {
  if (!sopName.value) return
  scenes.value = await listScenes(sopName.value)
  sceneName.value = scenes.value[0]?.name ?? ''
  if (sceneName.value) await loadScene()
}

async function loadScene(): Promise<void> {
  if (!sopName.value || !sceneName.value) return
  error.value = ''
  saved.value = false
  const spec = await getScene(sopName.value, sceneName.value)
  editorText.value = JSON.stringify(spec, null, 2)
}

async function saveScene(): Promise<void> {
  if (!sopName.value || !sceneName.value) return
  error.value = ''
  saved.value = false
  try {
    const spec = JSON.parse(editorText.value) as SceneSpecV2
    await putScene(sopName.value, sceneName.value, spec, null)
    saved.value = true
    await loadScenes()
  } catch (e) {
    error.value = e instanceof Error ? e.message : String(e)
  }
}

async function createScene(): Promise<void> {
  if (!sopName.value) return
  const name = prompt('scene 名（文件名，不含 .yaml）：')
  if (!name) return
  try {
    await putScene(sopName.value, name, emptySpec(name), null)
    await loadScenes()
    sceneName.value = name
    await loadScene()
  } catch (e) {
    error.value = e instanceof Error ? e.message : String(e)
  }
}

async function removeScene(): Promise<void> {
  if (!sopName.value || !sceneName.value) return
  if (!confirm(`删除 scene \`${sceneName.value}\`？`)) return
  try {
    await deleteScene(sopName.value, sceneName.value)
    await loadScenes()
  } catch (e) {
    error.value = e instanceof Error ? e.message : String(e)
  }
}

onMounted(loadSops)
</script>

<template>
  <div class="page">
    <h1>情景模式</h1>

    <div class="toolbar">
      <select v-model="sopName" @change="loadScenes">
        <option v-for="s in sops" :key="s.name" :value="s.name">
          {{ s.title || s.name }}（{{ s.scene_count }} 个 scene）
        </option>
      </select>

      <select v-model="sceneName" @change="loadScene">
        <option v-for="s in scenes" :key="s.name" :value="s.name">
          {{ s.title || s.name }}{{ s.is_entry ? '（入口）' : '' }}
        </option>
      </select>

      <button @click="createScene">新建 scene</button>
      <button @click="saveScene">保存</button>
      <button class="danger" @click="removeScene">删除</button>
    </div>

    <p v-if="error" class="error">{{ error }}</p>
    <p v-if="saved" class="ok">已保存。</p>

    <textarea v-model="editorText" class="editor" spellcheck="false" />
  </div>
</template>

<style scoped>
.page {
  padding: 24px;
  max-width: 1100px;
  margin: 0 auto;
  display: flex;
  flex-direction: column;
  gap: 12px;
}
h1 {
  font-size: 1.2rem;
  color: var(--ds-text-strong);
}
.toolbar {
  display: flex;
  gap: 8px;
  flex-wrap: wrap;
}
select,
button {
  padding: 6px 10px;
  border-radius: var(--ds-r-sm);
  border: 1px solid var(--ds-border);
  background: var(--ds-surface);
  color: var(--ds-text);
  font-size: 0.87rem;
}
button:hover {
  border-color: var(--ds-primary-border-soft);
  color: var(--ds-primary);
}
button.danger:hover {
  color: var(--ds-danger, #ff6b6b);
  border-color: var(--ds-danger, #ff6b6b);
}
.editor {
  flex: 1;
  min-height: 60vh;
  padding: 12px;
  border-radius: var(--ds-r-md);
  border: 1px solid var(--ds-border);
  background: var(--ds-panel);
  color: var(--ds-text);
  font-family: ui-monospace, SFMono-Regular, Menlo, monospace;
  font-size: 0.82rem;
  line-height: 1.5;
  resize: vertical;
}
.error {
  color: var(--ds-danger, #ff6b6b);
  font-size: 0.85rem;
  white-space: pre-wrap;
}
.ok {
  color: var(--ds-success, #4ade80);
  font-size: 0.85rem;
}
</style>
