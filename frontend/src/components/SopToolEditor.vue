<script setup lang="ts">
/**
 * 组合工具编辑器：本 SOP 的一个 Lua 工具。
 *
 * 脚本住在 `sops/<sop>/tools/<name>.lua`，由 `api/items.ts` 读写。
 * 面板样式沿用旧版 LuaToolsView：列表在左、表单在右、四个 tab。
 */
import { ref, watch } from 'vue'
import { ElMessage, ElMessageBox } from 'element-plus'
import LuaEditor from '@/components/policy/LuaEditor.vue'
import CodeEditor from '@/components/CodeEditor.vue'
import { createTool, updateTool, deleteTool, type ToolItem } from '@/api/items'

const props = defineProps<{ sop: string; item: ToolItem | null }>()
const emit = defineEmits<{ saved: []; deleted: [] }>()

const form = ref<ToolItem>(blank())
const paramsText = ref('{}')
const paramsError = ref('')
/** 两个可选的渲染模板，空串在保存时归一成 null */
const paramHtmlText = ref('')
/** 收起态单行摘要模板（纯文本） */
const paramsTextTpl = ref('')
const resultHtmlText = ref('')
/** 右侧 tab：参数 Schema / 参数模板 / Lua 脚本 / 结果模板 */
const activeTab = ref('script')
const isNew = ref(true)

function blank(): ToolItem {
  return {
    apiVersion: 2,
    name: '',
    chinese_name: '',
    group: '',
    description: '',
    parameters: { type: 'object', properties: {} },
    script: 'function run(input)\n  -- local r = tool["fs.list_dir"]({ path = input.path })\n  return "ok"\nend\n',
    tpl: null,
  }
}

watch(
  () => props.item,
  (v) => {
    isNew.value = !v
    form.value = v
      ? { ...v, parameters: JSON.parse(JSON.stringify(v.parameters ?? {})) }
      : blank()
    paramsText.value = JSON.stringify(form.value.parameters ?? {}, null, 2)
    paramsError.value = ''
    paramHtmlText.value = (form.value.tpl?.args as string) ?? ''
    paramsTextTpl.value = (form.value.tpl?.args_label as string) ?? ''
    resultHtmlText.value = (form.value.tpl?.result as string) ?? ''
    activeTab.value = 'script'
  },
  { immediate: true },
)

/** 校验并回写 parameters JSON */
function syncParams(): boolean {
  try {
    form.value.parameters = JSON.parse(paramsText.value || '{}')
    paramsError.value = ''
    return true
  } catch (e) {
    paramsError.value = `JSON 非法：${(e as Error).message}`
    return false
  }
}

async function save(): Promise<void> {
  if (!syncParams()) {
    activeTab.value = 'params'
    ElMessage.error(paramsError.value)
    return
  }
  if (!form.value.name.trim()) {
    ElMessage.warning('请填写工具名')
    return
  }
  // 空串归一成 null，避免存一堆空模板
  form.value.tpl = {
    args: paramHtmlText.value.trim() || null,
    args_label: paramsTextTpl.value.trim() || null,
    result: resultHtmlText.value.trim() || null,
  }
  try {
    if (isNew.value) {
      await createTool(props.sop, form.value)
      ElMessage.success('已创建，记得把它加进该 SOP 的工具白名单')
    } else {
      await updateTool(props.sop, props.item!.name, form.value, null)
      ElMessage.success('已保存，即时生效')
    }
    emit('saved')
  } catch (e) {
    ElMessage.error(`保存失败：${(e as Error).message}`)
  }
}

async function remove(): Promise<void> {
  if (isNew.value) return
  try {
    await ElMessageBox.confirm(`删除 SOP \`${props.sop}\` 里的组合工具 \`${props.item!.name}\`？`, '确认', {
      type: 'warning',
    })
  } catch {
    return
  }
  try {
    await deleteTool(props.sop, props.item!.name)
    ElMessage.success('已删除')
    emit('deleted')
  } catch (e) {
    ElMessage.error(`删除失败：${(e as Error).message}`)
  }
}
</script>

<template>
  <main class="editor">
    <div class="row">
      <label>工具名</label>
      <el-input v-model="form.name" :disabled="!isNew" placeholder="如 research（不含前缀，最终为 lua.research）" />
    </div>
    <div class="row">
      <label>中文名</label>
      <el-input v-model="form.chinese_name" placeholder="显示名" />
    </div>
    <div class="row">
      <label>分组</label>
      <el-input v-model="form.group" placeholder="如 文件.读取" />
    </div>
    <div class="row">
      <label>描述</label>
      <el-input v-model="form.description" type="textarea" :rows="2" placeholder="发给 LLM 的工具描述" />
    </div>
    <el-tabs v-model="activeTab" class="tabs">
      <el-tab-pane label="参数 Schema" name="params">
        <CodeEditor v-model="paramsText" lang="json" :max-height="360" />
        <div v-if="paramsError" class="err">{{ paramsError }}</div>
      </el-tab-pane>

      <el-tab-pane label="参数模板" name="paramHtml">
        <CodeEditor v-model="paramHtmlText" lang="html" :max-height="360" />
        <div class="hint">留空则用通用 JSON 展示</div>
        <div class="row" style="margin-top: 12px">
          <label>收起摘要</label>
          <el-input
            v-model="paramsTextTpl"
            placeholder="如 读取 {{ path }}，工具卡收起时显示这一行"
          />
          <div class="hint">纯文本，支持 <code v-pre>{{ 变量 }}</code> 与 <code v-pre>{% if x %}...{% endif %}</code>。留空则不显示</div>
        </div>
      </el-tab-pane>

      <el-tab-pane label="Lua 脚本" name="script">
        <LuaEditor v-model="form.script" />
      </el-tab-pane>

      <el-tab-pane label="结果模板" name="result">
        <CodeEditor v-model="resultHtmlText" lang="html" :max-height="360" />
        <div class="hint">留空则用纯文本展示</div>
      </el-tab-pane>
    </el-tabs>

    <div class="actions">
      <el-button type="primary" @click="save">{{ isNew ? '创建' : '保存' }}</el-button>
      <el-button v-if="!isNew" type="danger" plain @click="remove">删除</el-button>
    </div>
  </main>
</template>

<style scoped>
.editor {
  flex: 1;
  min-width: 0;
  overflow: auto;
}
.row {
  margin-bottom: 12px;
}
.row > label {
  display: block;
  font-size: 0.8rem;
  color: var(--ds-text-dim, #666);
  margin-bottom: 4px;
}
.row .err {
  color: #d33;
  font-size: 0.78rem;
  margin-top: 4px;
}
.hint {
  color: var(--ds-text-dim, #999);
  font-size: 0.78rem;
  margin-top: 4px;
}
.actions {
  padding-top: 4px;
}
</style>
