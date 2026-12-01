import type { ToolDef, Message } from '@/api/chat'

export function escapeHtml(str: string): string {
  return str
    .replace(/&/g, '&amp;')
    .replace(/</g, '&lt;')
    .replace(/>/g, '&gt;')
    .replace(/"/g, '&quot;')
    .replace(/'/g, '&#039;')
}

export function renderToolTemplate(
  template: string,
  data: Record<string, unknown>,
): string {
  if (!template) return ''

  // 1. Handle {% if var %}...{% endif %} conditionals
  let result = template.replace(
    /\{%\s*if\s+(\w+)\s*%\}([\s\S]*?)\{%\s*endif\s*%\}/g,
    (_: string, varName: string, content: string) => {
      const val = data[varName]
      if (val !== undefined && val !== null && val !== '' && val !== false && val !== 0) {
        // Recursively process nested templates inside the if block
        return renderToolTemplate(content, data)
      }
      return ''
    },
  )

  // 2. Handle {{ var }} interpolation
  result = result.replace(/\{\{\s*(\w+)\s*\}\}/g, (_: string, varName: string) => {
    const val = data[varName]
    if (val === undefined || val === null) return ''
    // 对象/数组直接 String() 会变 [object Object]，这里转成 JSON
    return escapeHtml(typeof val === 'object' ? JSON.stringify(val, null, 2) : String(val))
  })

  // 3. Handle {result} interpolation (used in result_html)
  result = result.replace(/\{result\}/g, () => {
    const val = data['result']
    if (val === undefined || val === null) return ''
    return escapeHtml(String(val))
  })

  return result
}

/**
 * 纯文本模板渲染：语法与 [`renderToolTemplate`] 完全一致（`{% if %}` / `{{ x }}`），
 * 但**不做 HTML 转义** —— 产物交给 Vue 的文本插值展示，转义那一步由 Vue 做。
 * 这里再转一遍的话，用户会看到 `&lt;` 这种字面量。
 */
export function renderToolText(
  template: string,
  data: Record<string, unknown>,
): string {
  if (!template) return ''

  let result = template.replace(
    /\{%\s*if\s+(\w+)\s*%\}([\s\S]*?)\{%\s*endif\s*%\}/g,
    (_: string, varName: string, content: string) => {
      const val = data[varName]
      return val !== undefined && val !== null && val !== '' && val !== false && val !== 0
        ? renderToolText(content, data)
        : ''
    },
  )

  result = result.replace(/\{\{\s*(\w+)\s*\}\}/g, (_: string, varName: string) => {
    const val = data[varName]
    if (val === undefined || val === null) return ''
    return typeof val === 'object' ? JSON.stringify(val) : String(val)
  })

  return result
}

/** 工具卡收起时的单行短描述模板。空串 = 没有。 */
export function getToolParamsText(allTools: ToolDef[], toolName: string): string {
  const tool = allTools.find(t => t.name === toolName)
  return tool?.params_text ?? ''
}

export function getToolTemplate(
  allTools: ToolDef[],
  toolName: string,
  type: 'params' | 'result',
): string {
  const tool = allTools.find(t => t.name === toolName)
  if (!tool) return ''
  return type === 'params' ? tool.params_html : tool.result_html
}

/**
 * 插件提供的**参数**视图模板。返回非空时前端会在沙箱 iframe 里渲染它，
 * 而不是走 params_html / JSON 兜底。内置工具恒为空串。
 */
export function getToolView(allTools: ToolDef[], toolName: string): string {
  const tool = allTools.find(t => t.name === toolName)
  return tool?.view_html ?? ''
}

export function findToolName(msg: Message, tool_use_id: string): string | null {
  const block = msg.content.find(b => b.type === 'tool_use' && b.id === tool_use_id)
  if (block && block.type === 'tool_use') return block.name
  return null
}
