<script setup lang="ts">
/**
 * 策略包编辑弹窗：表单 + Lua，不碰 JSON。
 * 只编辑 `policies`（策略包），工具包继续用 JSON。
 */
import { computed, ref, watch } from 'vue'
import { ElDialog, ElMessage } from 'element-plus'
import 'element-plus/es/components/dialog/style/css'
import { getPack, putPack, type PackScope } from '@/api/v2'
import LuaEditor from './LuaEditor.vue'

type PolicyKind = 'danger' | 'blacklist' | 'whitelist'

interface PolicyDef {
  kind: PolicyKind
  tool: string
  name: string
  script: string
  cases?: Array<{ params: Record<string, unknown>; expect: string }>
}

interface PolicyPackSpec {
  apiVersion: number
  name: string
  description: string
  extends: string[]
  remove: string[]
  policies: Record<string, PolicyDef>
}

const KIND_LABEL: Record<PolicyKind, string> = {
  danger: '危险检测',
  blacklist: '黑名单',
  whitelist: '白名单',
}
const KINDS = Object.keys(KIND_LABEL) as PolicyKind[]

const visible = defineModel<boolean>('modelValue', { default: false })

const props = defineProps<{
  scope: PackScope
  /** private 包时传 SOP 名 */
  sopName?: string
  /** 当前策略包名（文件名） */
  packName?: string
}>()

const spec = ref<PolicyPackSpec | null>(null)
const selName = ref<string | null>(null)
const draft = ref('')
const saving = ref(false)

const sop = computed(() => (props.scope === 'private' ? props.sopName : undefined))

async function load(): Promise<void> {
  if (!props.packName || !visible.value) return
  try {
    const raw = await getPack(props.scope, 'policies', props.packName, sop.value) as unknown as PolicyPackSpec
    spec.value = raw
    selName.value = Object.keys(raw.policies ?? {})[0] ?? null
    syncDraft()
  } catch (e) {
    ElMessage.error(`加载策略包失败：${e instanceof Error ? e.message : String(e)}`)
    spec.value = null
  }
}

watch(visible, v => { if (v) void load() })

const sel = computed<PolicyDef | null>(() => {
  if (!spec.value || !selName.value) return null
  return spec.value.policies[selName.value] ?? null
})

const keys = computed(() => Object.keys(spec.value?.policies ?? {}).sort())

function syncDraft(): void {
  draft.value = sel.value?.script ?? ''
}

function pick(name: string): void {
  selName.value = name
  syncDraft()
}

function newPolicy(): void {
  if (!spec.value) return
  const base = `policy_${keys.value.length + 1}`
  let name = base
  let i = 1
  while (spec.value.policies[name]) {
    name = `${base}_${i++}`
  }
  spec.value.policies[name] = {
    kind: 'blacklist',
    tool: '',
    name,
    script: 'function check(params)\n  return "pass"\nend\n',
  }
  selName.value = name
  syncDraft()
}

function removePolicy(): void {
  if (!spec.value || !selName.value) return
  if (!confirm(`删除策略「${selName.value}」？`)) return
  delete spec.value.policies[selName.value]
  selName.value = keys.value[0] ?? null
  syncDraft()
}

function applyScript(): void {
  const s = sel.value
  if (!spec.value || !selName.value || !s) return
  s.script = draft.value
  ElMessage.success('脚本已写入草稿，点保存才落盘')
}

async function save(): Promise<void> {
  if (!spec.value || !props.packName) return
  saving.value = true
  try {
    // 先写入当前脚本草稿
    if (sel.value) sel.value.script = draft.value
    await putPack(props.scope, 'policies', props.packName, spec.value as unknown as Record<string, unknown>, null, sop.value)
    ElMessage.success('已保存')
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
    title="策略包编辑器"
    width="960px"
    top="5vh"
    append-to-body
    destroy-on-close
  >
    <div v-if="spec" class="pk-root">
      <div class="pk-left">
        <div class="pk-tools">
          <button type="button" class="pk-btn" @click="newPolicy">＋ 新建策略</button>
          <button type="button" class="pk-btn danger" :disabled="!selName" @click="removePolicy">删除</button>
        </div>
        <div class="pk-list">
          <div
            v-for="k in keys"
            :key="k"
            :class="['pk-row', { on: selName === k }]"
            @click="pick(k)"
          >
            <span class="pk-kind" :class="`k-${spec.policies[k]?.kind}`">{{ KIND_LABEL[spec.policies[k]?.kind as PolicyKind] ?? spec.policies[k]?.kind }}</span>
            <span class="pk-name">{{ k }}</span>
            <span class="pk-tool">{{ spec.policies[k]?.tool || '（未绑工具）' }}</span>
          </div>
        </div>
      </div>

      <div class="pk-right">
        <template v-if="sel">
          <div class="pk-fields">
            <label class="pk-label">策略名（唯一）</label>
            <input :value="selName ?? ''" class="pk-input" disabled />

            <label class="pk-label">类型</label>
            <select v-model="sel.kind" class="pk-input">
              <option v-for="k in KINDS" :key="k" :value="k">{{ KIND_LABEL[k] }}</option>
            </select>

            <label class="pk-label">绑定的工具（内部名）</label>
            <input v-model="sel.tool" class="pk-input" placeholder="如 fs.run_command" />

            <label class="pk-label">脚本（function check(params)）</label>
            <LuaEditor v-model="draft" />
            <button type="button" class="pk-btn" @click="applyScript">写入草稿</button>
          </div>
        </template>
        <p v-else class="pk-empty">新建或选一个策略。</p>
      </div>
    </div>
    <p v-else class="pk-empty">请先在包里选一个策略包。</p>

    <template #footer>
      <button type="button" class="pk-btn" @click="visible = false">取消</button>
      <button type="button" class="pk-btn primary" :disabled="saving" @click="save">
        {{ saving ? '保存中…' : '保存' }}
      </button>
    </template>
  </ElDialog>
</template>

<style scoped>
.pk-root { display: flex; gap: 16px; min-height: 480px; }
.pk-left { width: 300px; flex-shrink: 0; display: flex; flex-direction: column; gap: 8px; }
.pk-tools { display: flex; gap: 8px; }
.pk-list { flex: 1; overflow-y: auto; display: flex; flex-direction: column; gap: 4px; border: 1px solid var(--ds-border); border-radius: var(--ds-r-sm); padding: 6px; }
.pk-row { display: flex; align-items: center; gap: 6px; padding: 6px 8px; border-radius: var(--ds-r-sm); cursor: pointer; border: 1px solid transparent; }
.pk-row:hover { background: var(--ds-surface-2); }
.pk-row.on { border-color: var(--ds-primary, #4f8cff); background: var(--ds-primary-bg); }
.pk-kind { flex-shrink: 0; font-size: 10px; padding: 1px 5px; border-radius: var(--ds-r-sm); border: 1px solid var(--ds-border); color: var(--ds-text-dim); }
.pk-kind.k-danger { border-color: var(--ds-danger); color: var(--ds-danger); }
.pk-kind.k-whitelist { border-color: var(--ds-success); color: var(--ds-success); }
.pk-name { flex: 1; min-width: 0; font-size: 12px; font-family: var(--ds-font-mono); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.pk-tool { max-width: 90px; font-size: 10px; color: var(--ds-text-dim); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.pk-right { flex: 1; min-width: 0; overflow-y: auto; }
.pk-fields { display: flex; flex-direction: column; gap: 6px; }
.pk-label { font-size: 11px; color: var(--ds-text-dim); text-transform: uppercase; letter-spacing: .04em; }
.pk-input { width: 100%; box-sizing: border-box; padding: 6px 8px; border: 1px solid var(--ds-border); border-radius: var(--ds-r-sm); background: var(--ds-surface); color: var(--ds-text); font-size: 13px; font-family: inherit; }
.pk-empty { color: var(--ds-text-dim); font-size: 12px; padding: 12px 0; }
.pk-btn { padding: 5px 10px; border: 1px solid var(--ds-border); border-radius: var(--ds-r-sm); background: var(--ds-surface); color: var(--ds-text); font-size: 12px; cursor: pointer; }
.pk-btn.primary { border-color: var(--ds-primary, #4f8cff); background: var(--ds-primary, #4f8cff); color: #fff; }
.pk-btn.danger { color: var(--ds-danger); }
.pk-btn:disabled { opacity: .5; cursor: not-allowed; }
</style>
