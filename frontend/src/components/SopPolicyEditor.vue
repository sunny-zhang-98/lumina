<script setup lang="ts">
/**
 * 策略编辑器：单条策略的编辑面板（右侧）。
 *
 * 样式沿用旧版 SopPolicyDialog 的右栏：标题 + kind 标签 + Lua 编辑器 + 操作按钮。
 * 左侧列表选哪个策略，这里就编辑哪个；表单字段（name / tool / kind / 用例）仍在。
 */
import { computed, ref, watch } from 'vue'
import { ElMessage } from 'element-plus'
import LuaEditor from '@/components/policy/LuaEditor.vue'
import PolicyCaseTable from '@/components/policy/PolicyCaseTable.vue'
import PolicyCasePicker from '@/components/policy/PolicyCasePicker.vue'
import {
  createPolicy,
  updatePolicy,
  deletePolicy,
  type PolicyItem,
  type PolicyKind,
  type ToolItem,
} from '@/api/items'

const KIND_LABEL: Record<PolicyKind, string> = {
  danger: '危险检测',
  blacklist: '黑名单',
  whitelist: '白名单',
}

const props = defineProps<{
  sop: string
  item: PolicyItem | null
  tools: ToolItem[]
}>()

const emit = defineEmits<{ saved: []; deleted: [] }>()

const form = ref<PolicyItem>(blank())
const picking = ref(false)
const isNew = ref(false)

function blank(): PolicyItem {
  return {
    apiVersion: 2,
    name: '',
    tool: '',
    chinese_name: '',
    description: '',
    kind: 'danger',
    script: '',
    cases: [],
  }
}

watch(
  () => props.item,
  (v) => {
    isNew.value = !v
    form.value = v ? { ...v, cases: [...v.cases] } : blank()
  },
  { immediate: true },
)

const kindOptions: { label: string; value: PolicyKind }[] = [
  { label: '危险检测（danger）', value: 'danger' },
  { label: '黑名单（blacklist）', value: 'blacklist' },
  { label: '白名单（whitelist）', value: 'whitelist' },
]

const toolOptions = computed(() => props.tools.map(t => t.name))

watch(
  () => form.value.kind,
  (k) => {
    // 换 kind 时清掉与新 kind 不兼容的 expect
    const ok = k === 'danger' ? ['safe', 'risky'] : ['pass', 'ask', 'deny']
    form.value.cases = form.value.cases.map(c => (ok.includes(c.expect) ? c : { ...c, expect: ok[0]! }))
  },
)

function addCase(): void {
  form.value.cases.push({ params: {}, expect: form.value.kind === 'danger' ? 'safe' : 'pass' })
}

function updateCase(i: number, expect: string): void {
  const c = form.value.cases[i]
  if (c) c.expect = expect
}

function removeCase(i: number): void {
  form.value.cases.splice(i, 1)
}

function addFromPicker(params: Record<string, unknown>, expect: string): void {
  form.value.cases.push({ params, expect })
}

async function save(): Promise<void> {
  if (!form.value.name.trim()) {
    ElMessage.error('策略名不能为空')
    return
  }
  if (!form.value.tool.trim()) {
    ElMessage.error('请选择绑定的工具')
    return
  }
  try {
    if (isNew.value) {
      await createPolicy(props.sop, form.value)
      ElMessage.success('已创建')
    } else {
      await updatePolicy(props.sop, props.item!.name, form.value, null)
      ElMessage.success('已保存')
    }
    emit('saved')
  } catch (e) {
    ElMessage.error(`保存失败：${e instanceof Error ? e.message : String(e)}`)
  }
}

async function remove(): Promise<void> {
  if (isNew.value) return
  if (!confirm(`删除策略「${form.value.name}」？引用它的场景会失去这条策略。`)) return
  try {
    await deletePolicy(props.sop, props.item!.name)
    ElMessage.success('已删除')
    emit('deleted')
  } catch (e) {
    ElMessage.error(`删除失败：${e instanceof Error ? e.message : String(e)}`)
  }
}
</script>

<template>
  <div class="editor">
    <div class="rt-row">
      <strong class="rt">{{ isNew ? '新建策略' : form.name || form.chinese_name || '未命名' }}</strong>
      <span class="kind-tag">{{ KIND_LABEL[form.kind] ?? form.kind }}</span>
    </div>

    <div class="row">
      <span class="lbl">策略名</span>
      <input v-model="form.name" class="ipt" placeholder="策略名（也是唯一标识，不能重复）" :disabled="!isNew" />
    </div>

    <div class="row">
      <span class="lbl">中文名</span>
      <input v-model="form.chinese_name" class="ipt" placeholder="中文名" />
    </div>

    <div class="row">
      <span class="lbl">类型</span>
      <el-radio-group v-model="form.kind" size="small" class="kind-seg">
        <el-radio-button v-for="k in kindOptions" :key="k.value" :value="k.value">{{ k.label }}</el-radio-button>
      </el-radio-group>
    </div>

    <div class="row">
      <span class="lbl">绑定工具</span>
      <el-select v-model="form.tool" filterable placeholder="选择本 SOP 的工具" class="kind">
        <el-option v-for="t in toolOptions" :key="t" :label="t" :value="t" />
      </el-select>
    </div>

    <div class="row">
      <span class="lbl">说明</span>
      <input v-model="form.description" class="ipt" placeholder="说明" />
    </div>

    <LuaEditor v-model="form.script" />

    <div class="ops">
      <button type="button" class="btn primary" @click="save">保存脚本</button>
      <button v-if="!isNew" type="button" class="btn danger" @click="remove">删除策略</button>
    </div>

    <div class="sec-title">
      用例
      <span class="case-count">{{ form.cases.length }}</span>
    </div>
    <PolicyCaseTable
      :cases="form.cases"
      :kind="form.kind"
      @update="updateCase"
      @remove="removeCase"
      @add="addCase"
    />
    <div class="case-actions">
      <button type="button" class="btn" @click="picking = true">＋ 从历史挑</button>
      <button type="button" class="btn" @click="addCase">＋ 加一条</button>
    </div>
    <PolicyCasePicker
      v-model="picking"
      :kind="form.kind"
      :tool="form.tool"
      @add="addFromPicker"
    />
  </div>
</template>

<style scoped>
.editor {
  display: flex;
  flex-direction: column;
  gap: 10px;
  min-width: 0;
}
.rt-row {
  display: flex;
  align-items: center;
  gap: 8px;
}
.rt {
  margin: 0;
  font-size: 0.92rem;
  color: var(--ds-text-strong);
}
.kind-tag {
  font-size: 0.7rem;
  padding: 2px 6px;
  border-radius: var(--ds-r-sm);
  border: 1px solid var(--ds-border-strong);
  color: var(--ds-text-dim);
}
.row {
  display: flex;
  align-items: center;
  gap: 8px;
}
.lbl {
  font-size: 12px;
  color: var(--ds-text-dim);
  width: 60px;
  flex: none;
}
.ipt {
  flex: 1;
  min-width: 0;
  box-sizing: border-box;
  padding: 7px 10px;
  border: 1px solid var(--ds-border);
  border-radius: var(--ds-r-sm);
  background: var(--ds-surface-2);
  color: var(--ds-text);
  font-size: 0.85rem;
  font-family: inherit;
}
.kind {
  flex: 1;
  min-width: 0;
}
.kind-seg {
  flex: 1;
  min-width: 0;
}
.ops {
  display: flex;
  gap: 8px;
  flex-wrap: wrap;
}
.btn {
  padding: 6px 12px;
  border: 1px solid var(--ds-border-strong);
  border-radius: var(--ds-r-sm);
  background: var(--ds-surface);
  color: var(--ds-text);
  font-size: 0.8rem;
  font-family: inherit;
  cursor: pointer;
}
.btn.primary {
  border-color: var(--ds-primary);
  background: var(--ds-primary);
  color: #fff;
}
.btn.danger {
  border-color: var(--ds-danger-border, var(--ds-danger));
  color: var(--ds-danger);
}
.sec-title {
  font-size: 12px;
  color: var(--ds-text-dim);
  margin-top: 6px;
  display: flex;
  align-items: center;
  gap: 6px;
}
.case-count {
  color: var(--ds-text-soft);
}
.case-actions {
  display: flex;
  gap: 6px;
}
</style>
