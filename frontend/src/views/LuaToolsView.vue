<script setup lang="ts">
/**
 * Lua 组合工具管理页：列表 + 编辑表单。
 *
 * 脚本住在某份 SOP 的 `sop.yaml` 里（`scripts` 表），不是独立的库表 ——
 * 所以每一条都属于某个 `(sop, name)`，页面上必须先选 SOP 再写。
 *
 * 脚本是一段 Lua，定义 `function run(input)`，里面用 `tool["内部名"]({...})` 编排既有工具。
 * 后端见 `src/api/lua_tools.rs`。
 */
import { computed, onMounted, ref } from 'vue'
import { ElMessage, ElMessageBox } from 'element-plus'
import {
  createLuaTool,
  deleteLuaTool,
  listLuaTools,
  updateLuaTool,
  type LuaTool,
  type LuaToolBody,
} from '@/api/luaTools'
import { listSops } from '@/api/luaTools'
import LuaEditor from '@/components/policy/LuaEditor.vue'
import CodeEditor from '@/components/CodeEditor.vue'

const rows = ref<LuaTool[]>([])
/** 可选 SOP 名。写操作必须指定一个。 */
const sops = ref<string[]>([])
const loading = ref(false)
/** null = 新建；否则是 `"<sop>\u0000<name>"`，见 `rowKey`。 */
const editingKey = ref<string | null>(null)

/** 行的身份是 `(sop, name)` 这一对，不是某个 id。 */
function rowKey(r: { sop: string; name: string }): string {
  return `${r.sop}\u0000${r.name}`
}

const form = ref<LuaToolBody>(blankForm())
const paramsText = ref('')
const paramsError = ref('')
/** 两个可选的渲染模板，空串在保存时归一成 null */
const paramHtmlText = ref('')
/** 收起态单行摘要模板（纯文本） */
const paramsTextTpl = ref('')
const resultHtmlText = ref('')
/** 右侧 tab：参数 Schema / 参数模板 / Lua 脚本 / 结果模板 */
const activeTab = ref('script')

function blankForm(): LuaToolBody {
  return {
    sop: sops.value[0] ?? '',
    name: '',
    chinese_name: '',
    group: '',
    description: '',
    parameters: { type: 'object', properties: {} },
    script: 'function run(input)\n  -- local r = tool["fs.list_dir"]({ path = input.path })\n  return "ok"\nend\n',
    params_html: null,
    params_text: null,
    result_html: null,
  }
}

const editing = computed(() => editingKey.value !== null)

async function load(): Promise<void> {
  loading.value = true
  try {
    rows.value = await listLuaTools()
  } catch (e) {
    ElMessage.error('加载失败')
    console.error(e)
  } finally {
    loading.value = false
  }
}

function startNew(): void {
  editingKey.value = null
  form.value = blankForm()
  paramsText.value = JSON.stringify(form.value.parameters, null, 2)
  paramsError.value = ''
  paramHtmlText.value = ''
  paramsTextTpl.value = ''
  resultHtmlText.value = ''
  activeTab.value = 'script'
}

function startEdit(row: LuaTool): void {
  editingKey.value = rowKey(row)
  form.value = {
    sop: row.sop,
    name: row.name,
    chinese_name: row.chinese_name,
    group: row.group,
    description: row.description,
    parameters: row.parameters,
    script: row.script,
    params_html: row.params_html,
    result_html: row.result_html,
  }
  paramsText.value = JSON.stringify(row.parameters ?? {}, null, 2)
  paramsError.value = ''
  paramHtmlText.value = row.params_html ?? ''
  paramsTextTpl.value = row.params_text ?? ''
  resultHtmlText.value = row.result_html ?? ''
}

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
    // JSON 非法时切到参数页让用户看到错误
    activeTab.value = 'params'
    ElMessage.error(paramsError.value)
    return
  }
  if (!form.value.name.trim()) {
    ElMessage.warning('请填写工具名')
    return
  }
  if (!form.value.sop) {
    ElMessage.warning('请先选择要写进哪份 SOP')
    return
  }
  // 空串归一成 null，避免存一堆空模板
  form.value.params_html = paramHtmlText.value.trim() || null
  form.value.params_text = paramsTextTpl.value.trim() || null
  form.value.result_html = resultHtmlText.value.trim() || null
  try {
    if (editingKey.value) {
      // 路径上是**旧名**，body 里的 name 是新名 —— 改名也走这条。
      // `[1]` 在 noUncheckedIndexedAccess 下是 `string | undefined`，但
      // editingKey 一定是 `rowKey()` 拼出来的 `sop\0name`，第二段必然存在。
      const oldName = editingKey.value.split('\u0000')[1] ?? ''
      // sop 上面已经校验过非空，这里断言只为消掉类型上的 `string | undefined`
      await updateLuaTool(form.value.sop!, oldName, form.value)
      ElMessage.success('已保存，即时生效')
    } else {
      await createLuaTool(form.value)
      ElMessage.success('已创建，记得把它加进该 SOP 的 tools 白名单')
    }
    await load()
    editingKey.value = rowKey({ sop: form.value.sop, name: form.value.name })
  } catch (e) {
    ElMessage.error(`保存失败：${(e as Error).message}`)
  }
}

async function remove(row: LuaTool): Promise<void> {
  try {
    await ElMessageBox.confirm(`删除 SOP \`${row.sop}\` 里的组合工具 \`${row.name}\`？`, '确认', {
      type: 'warning',
    })
  } catch {
    return
  }
  try {
    await deleteLuaTool(row.sop, row.name)
    if (editingKey.value === rowKey(row)) startNew()
    await load()
    ElMessage.success('已删除')
  } catch (e) {
    ElMessage.error(`删除失败：${(e as Error).message}`)
  }
}

onMounted(async () => {
  try {
    sops.value = await listSops()
  } catch (e) {
    console.error(e)
  }
  startNew()
  void load()
})
</script>

<template>
  <div class="lua-tools">
    <aside class="list">
      <div class="list-head">
        <span>组合工具</span>
        <el-button size="small" type="primary" @click="startNew">+ 新建</el-button>
      </div>
      <el-scrollbar v-loading="loading">
        <div
          v-for="row in rows"
          :key="rowKey(row)"
          class="item"
          :class="{ active: rowKey(row) === editingKey }"
          @click="startEdit(row)"
        >
          <div class="name">{{ row.chinese_name || row.name }}</div>
          <div class="meta">{{ row.sop }} · {{ row.name }}</div>
          <el-button
            class="del"
            size="small"
            text
            type="danger"
            @click.stop="remove(row)"
          >删</el-button>
        </div>
        <div v-if="!rows.length && !loading" class="empty">还没有组合工具</div>
      </el-scrollbar>
    </aside>

    <main class="editor">
      <div class="row">
        <label>SOP</label>
        <el-select v-model="form.sop" placeholder="写进哪份 SOP" filterable>
          <el-option v-for="s in sops" :key="s" :label="s" :value="s" />
        </el-select>
      </div>
      <div class="row">
        <label>工具名</label>
        <el-input v-model="form.name" placeholder="如 research（不含前缀，最终为 lua.research）" />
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
        <el-button type="primary" @click="save">{{ editing ? '保存' : '创建' }}</el-button>
      </div>
    </main>
  </div>
</template>

<style scoped>
.lua-tools {
  display: flex;
  height: 100%;
  gap: 12px;
  padding: 12px;
  box-sizing: border-box;
}
.list {
  width: 260px;
  flex: none;
  display: flex;
  flex-direction: column;
  border-right: 1px solid var(--ds-border, #eee);
}
.list-head {
  display: flex;
  justify-content: space-between;
  align-items: center;
  padding: 0 8px 8px;
  font-weight: 600;
}
.item {
  position: relative;
  padding: 8px 30px 8px 10px;
  border-radius: 6px;
  cursor: pointer;
}
.item:hover { background: var(--ds-hover, #f5f5f5); }
.item.active { background: var(--ds-active, #e8f0fe); }
.item .name { font-size: 0.9rem; }
.item .meta { font-size: 0.72rem; color: var(--ds-text-dim, #999); }
.item .del { position: absolute; top: 50%; right: 4px; transform: translateY(-50%); }
.empty { padding: 16px; color: #999; font-size: 0.85rem; text-align: center; }
.editor {
  flex: 1;
  min-width: 0;
  overflow: auto;
}
.row { margin-bottom: 12px; }
.row > label {
  display: block;
  font-size: 0.8rem;
  color: var(--ds-text-dim, #666);
  margin-bottom: 4px;
}
.row .err { color: #d33; font-size: 0.78rem; margin-top: 4px; }
.hint { color: var(--ds-text-dim, #999); font-size: 0.78rem; margin-top: 4px; }
.mono :deep(textarea) { font-family: ui-monospace, monospace; font-size: 0.85rem; }
.actions { padding-top: 4px; }
</style>
