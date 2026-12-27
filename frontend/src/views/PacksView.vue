<script setup lang="ts">
/**
 * 包（pack）管理页 —— 工具包 / 策略包的继承、组合都在这里。
 */
import { onMounted, ref } from 'vue'
import {
  deletePack,
  getPack,
  listPacks,
  listSopsV2,
  putPack,
  type PackKind,
  type PackMetaV2,
  type PackScope,
} from '@/api/v2'
import PolicyPackDialog from '@/components/policy/PolicyPackDialog.vue'

const sops = ref<{ name: string; title: string | null }[]>([])
const scope = ref<PackScope>('global')
const kind = ref<PackKind>('tools')
const sopName = ref('')
const packs = ref<PackMetaV2[]>([])
const packName = ref('')
const editorText = ref('')
const error = ref('')
const saved = ref(false)
const showPolicyDialog = ref(false)

function emptyPack(name: string): Record<string, unknown> {
  if (kind.value === 'tools') {
    return {
      apiVersion: 2,
      name,
      description: '',
      extends: [],
      remove: [],
      tools: {},
    }
  }
  return {
    apiVersion: 2,
    name,
    description: '',
    extends: [],
    remove: [],
    policies: {},
  }
}

async function loadSops(): Promise<void> {
  sops.value = await listSopsV2()
  if (sops.value.length > 0) sopName.value = sops.value[0]!.name
}

async function loadPacks(): Promise<void> {
  if (scope.value === 'private' && !sopName.value) return
  packs.value = await listPacks(scope.value, kind.value, scope.value === 'private' ? sopName.value : undefined)
  packName.value = packs.value[0]?.name ?? ''
  if (packName.value) await loadPack()
}

async function loadPack(): Promise<void> {
  if (!packName.value) return
  error.value = ''
  saved.value = false
  const spec = await getPack(scope.value, kind.value, packName.value, scope.value === 'private' ? sopName.value : undefined)
  editorText.value = JSON.stringify(spec, null, 2)
}

async function savePack(): Promise<void> {
  if (!packName.value) return
  error.value = ''
  saved.value = false
  try {
    const spec = JSON.parse(editorText.value) as Record<string, unknown>
    await putPack(scope.value, kind.value, packName.value, spec, null, scope.value === 'private' ? sopName.value : undefined)
    saved.value = true
    await loadPacks()
  } catch (e) {
    error.value = e instanceof Error ? e.message : String(e)
  }
}

async function createPack(): Promise<void> {
  const name = prompt('包名（文件名，不含 .yaml）：')
  if (!name) return
  try {
    await putPack(scope.value, kind.value, name, emptyPack(name), null, scope.value === 'private' ? sopName.value : undefined)
    await loadPacks()
    packName.value = name
    await loadPack()
  } catch (e) {
    error.value = e instanceof Error ? e.message : String(e)
  }
}

async function removePack(): Promise<void> {
  if (!packName.value) return
  if (!confirm(`删除包 \`${packName.value}\`？`)) return
  try {
    await deletePack(scope.value, kind.value, packName.value, scope.value === 'private' ? sopName.value : undefined)
    await loadPacks()
  } catch (e) {
    error.value = e instanceof Error ? e.message : String(e)
  }
}

onMounted(async () => {
  await loadSops()
  await loadPacks()
})
</script>

<template>
  <div class="page">
    <h1>包</h1>

    <div class="toolbar">
      <select v-model="scope" @change="loadPacks">
        <option value="global">全局包</option>
        <option value="private">私有包</option>
      </select>

      <select v-if="scope === 'private'" v-model="sopName" @change="loadPacks">
        <option v-for="s in sops" :key="s.name" :value="s.name">
          {{ s.title || s.name }}
        </option>
      </select>

      <select v-model="kind" @change="loadPacks">
        <option value="tools">工具包</option>
        <option value="policies">策略包</option>
      </select>

      <select v-model="packName" @change="loadPack">
        <option v-for="p in packs" :key="p.name" :value="p.name">
          {{ p.name }}
        </option>
      </select>

      <button @click="createPack">新建</button>
      <button @click="savePack">保存</button>
      <button v-if="kind === 'policies'" @click="showPolicyDialog = true">策略编辑器</button>
      <button class="danger" @click="removePack">删除</button>
    </div>

    <p v-if="error" class="error">{{ error }}</p>
    <p v-if="saved" class="ok">已保存。</p>

    <textarea v-model="editorText" class="editor" spellcheck="false" />

    <PolicyPackDialog
      v-if="kind === 'policies'"
      v-model="showPolicyDialog"
      :scope="scope"
      :sop-name="scope === 'private' ? sopName : undefined"
      :pack-name="packName"
    />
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
