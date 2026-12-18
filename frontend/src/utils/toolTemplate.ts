import type { ToolDef, Message } from '@/api/chat'

export function escapeHtml(str: string): string {
  return str
    .replace(/&/g, '&amp;')
    .replace(/</g, '&lt;')
    .replace(/>/g, '&gt;')
    .replace(/"/g, '&quot;')
    .replace(/'/g, '&#039;')
}

/** 取 `a.b.c` 路径上的值（单段就是 `data[name]`）。 */
function pick(data: Record<string, unknown>, path: string): unknown {
  let cur: unknown = data
  for (const key of path.split('.')) {
    if (cur === null || cur === undefined || typeof cur !== 'object') return undefined
    cur = (cur as Record<string, unknown>)[key]
  }
  return cur
}

/** `{% if %}` 的真值判定：空串 / null / undefined / false / 0 都算假。 */
function truthy(v: unknown): boolean {
  return v !== undefined && v !== null && v !== '' && v !== false && v !== 0
}

/**
 * 模板引擎的本体。`escape` 决定插值是否做 HTML 转义：
 * `renderToolTemplate` 是（产物要进 `v-html` / iframe），`renderToolText` 否
 * （产物交给 Vue 的文本插值，Vue 自己转义）。
 *
 * 支持的语法就三样，够用且不会长成第二个模板语言：
 * - `{% if x %}…{% endif %}`（条件）
 * - `{% for row in lines %}…{% endfor %}`（遍历，循环体内 `{{ row.xxx }}` 取字段）
 * - `{{ a.b }}` 插值（点号取字段）
 */
function render(
  template: string,
  data: Record<string, unknown>,
  escape: boolean,
): string {
  if (!template) return ''

  const interp = (v: unknown): string => {
    if (v === undefined || v === null) return ''
    // 对象/数组直接 String() 会变 [object Object]，转成 JSON 更可读
    const s = typeof v === 'object' ? JSON.stringify(v, null, escape ? 2 : undefined) : String(v)
    return escape ? escapeHtml(s) : s
  }

  // 1. {% for item in list %}…{% endfor %}
  let result = template.replace(
    /\{%\s*for\s+(\w+)\s+in\s+([\w.]+)\s*%\}([\s\S]*?)\{%\s*endfor\s*%\}/g,
    (_: string, item: string, listPath: string, body: string) => {
      const list = pick(data, listPath)
      if (!Array.isArray(list)) return ''
      return list
        .map(el => render(body, { ...data, [item]: el }, escape))
        .join('')
    },
  )

  // 2. {% if x %}…{% endif %}
  result = result.replace(
    /\{%\s*if\s+([\w.]+)\s*%\}([\s\S]*?)\{%\s*endif\s*%\}/g,
    (_: string, path: string, content: string) =>
      truthy(pick(data, path)) ? render(content, data, escape) : '',
  )

  // 3. {{ a.b }} 插值
  result = result.replace(/\{\{\s*([\w.]+)\s*\}\}/g, (_: string, path: string) =>
    interp(pick(data, path)),
  )

  // 4. {result} 插值（旧的 result 模板写法，保留兼容）
  if (escape) {
    result = result.replace(/\{result\}/g, () => interp(data['result']))
  }

  return result
}

/**
 * 渲染模板 → HTML。语法 `{% if %}` / `{% for %}` / `{{ a.b }}`，插值会做 HTML 转义。
 *
 * 产物**一律不可信**（模板与数据都可能来自插件）：调用方必须把它塞进沙箱 iframe。
 */
export function renderToolTemplate(
  template: string,
  data: Record<string, unknown>,
): string {
  return render(template, data, true)
}

/**
 * 纯文本模板渲染：语法与 [`renderToolTemplate`] 完全一致，但**不做 HTML 转义** ——
 * 产物交给 Vue 的文本插值展示，转义那一步由 Vue 做。这里再转一遍的话，
 * 用户会看到 `&lt;` 这种字面量。
 */
export function renderToolText(
  template: string,
  data: Record<string, unknown>,
): string {
  return render(template, data, false)
}

/** 工具卡收起时的单行短描述模板（`tpl.args_label`）。空串 = 没有。 */
export function getToolArgsLabel(allTools: ToolDef[], toolName: string): string {
  const tool = allTools.find(t => t.name === toolName)
  return tool?.tpl?.args_label ?? ''
}

/**
 * 工具声明的**预览**模板（`tpl.preview`）。空串 = 没有 → 前端回落 JSON 展示。
 *
 * 与 `tpl.args` / `tpl.result` 的区别：那两个渲染的是**参数 / 结果**，
 * `tpl.preview` 是**渲染预览数据**的模板（数据来自 `Tool::preview`）。
 */
export function getToolPreviewTpl(allTools: ToolDef[], toolName: string): string {
  return allTools.find(t => t.name === toolName)?.tpl?.preview ?? ''
}

export function getToolTemplate(
  allTools: ToolDef[],
  toolName: string,
  type: 'params' | 'result',
): string {
  const tool = allTools.find(t => t.name === toolName)
  if (!tool) return ''
  return type === 'params' ? (tool.tpl?.args ?? '') : (tool.tpl?.result ?? '')
}

/**
 * 这个工具渲染出来的 HTML 是否必须进沙箱 iframe。
 *
 * 只有**插件**的模板不可信（内容来自外部进程）：它的产物一律进 `PluginSandbox`。
 * 内置 / lua 工具的模板是仓库 / SOP 里写的，沿用原来的 v-html 直出 ——
 * 它们引用了主文档的 CSS 变量（`var(--ds-text-dim)` 之类），进 iframe 反而没有样式。
 */
export function isSandboxedTool(allTools: ToolDef[], toolName: string): boolean {
  return allTools.find(t => t.name === toolName)?.source === 'plugin'
}

export function findToolName(msg: Message, tool_use_id: string): string | null {
  const block = msg.content.find(b => b.type === 'tool_use' && b.id === tool_use_id)
  if (block && block.type === 'tool_use') return block.name
  return null
}
