// Lua 组合工具：类型与请求。后端见 `src/api/lua_tools.rs`。
//
// **没有 id**：组合工具现在住 `sop.yaml` 的 `scripts` 表里，身份是
// `(sop, name)` 这一对 key。所以每个写请求都得带上 `sop` —— 页面没有
// 会话上下文，必须由用户先选好写进哪份 SOP。

import type { ToolTpl } from '@/api/chat'

export interface LuaTool {
  /** 所属 SOP 名。 */
  sop: string
  /** `scripts` 里的 key（不带 `lua.` 前缀）。 */
  name: string
  /** 注册进工具表的完整内部名，`lua.<name>`。 */
  full_name: string
  chinese_name: string
  group: string
  description: string
  parameters: unknown
  script: string
  /** 渲染模板组（jinja2）：args / args_label / result / preview / result_label */
  tpl: ToolTpl | null
  /** 在不在该 SOP 的 `tools` 白名单里。不在 = 模型看不见它。 */
  granted: boolean
}

/** 新建 / 修改时提交的载荷 */
export interface LuaToolBody {
  /** 目标 SOP。PUT 时也可走 query。 */
  sop?: string
  name: string
  chinese_name: string
  group: string
  description: string
  parameters: unknown
  script: string
  /** 渲染模板组（jinja2）：args / args_label / result / preview / result_label */
  tpl?: ToolTpl | null
}

async function req<T>(url: string, init?: RequestInit): Promise<T> {
  const resp = await fetch(url, {
    headers: { 'Content-Type': 'application/json' },
    ...init,
  })
  if (!resp.ok) throw new Error(`${url}: ${resp.status} ${await resp.text()}`)
  return resp.status === 204 ? (undefined as T) : ((await resp.json()) as T)
}

/** 列出组合工具。`sop` 省略 = 所有 SOP 的都列。 */
export const listLuaTools = (sop?: string) =>
  req<LuaTool[]>('/api/lua-tools' + (sop ? `?sop=${encodeURIComponent(sop)}` : ''))

export const createLuaTool = (b: LuaToolBody) =>
  req<LuaTool>('/api/lua-tools', { method: 'POST', body: JSON.stringify(b) })

/** 改名也走这里：路径上的 `name` 是旧名，body 里的 `name` 是新名。 */
export const updateLuaTool = (sop: string, name: string, b: LuaToolBody) =>
  req<LuaTool>(`/api/lua-tools/${encodeURIComponent(name)}?sop=${encodeURIComponent(sop)}`, {
    method: 'PUT',
    body: JSON.stringify(b),
  })

export const deleteLuaTool = (sop: string, name: string) =>
  req<void>(`/api/lua-tools/${encodeURIComponent(name)}?sop=${encodeURIComponent(sop)}`, {
    method: 'DELETE',
  })

/** 可选 SOP 名清单。写组合工具前必须先选一个 —— 脚本住在 `sop.yaml` 里。 */
export async function listSops(): Promise<string[]> {
  const items = await req<{ name: string }[]>('/api/sops')
  return items.map((s) => s.name)
}
