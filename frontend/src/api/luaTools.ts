// Lua 组合工具：类型与请求。后端见 `src/api/lua_tools.rs`。

export interface LuaTool {
  id: string
  name: string
  chinese_name: string
  group: string
  description: string
  parameters: unknown
  script: string
  params_html: string | null
  result_html: string | null
  created_at: string
  updated_at: string
}

/** 新建 / 修改时提交的载荷 */
export interface LuaToolBody {
  name: string
  chinese_name: string
  group: string
  description: string
  parameters: unknown
  script: string
  params_html?: string | null
  result_html?: string | null
}

async function req<T>(url: string, init?: RequestInit): Promise<T> {
  const resp = await fetch(url, {
    headers: { 'Content-Type': 'application/json' },
    ...init,
  })
  if (!resp.ok) throw new Error(`${url}: ${resp.status} ${await resp.text()}`)
  return resp.status === 204 ? (undefined as T) : ((await resp.json()) as T)
}

export const listLuaTools = () => req<LuaTool[]>('/api/lua-tools')

export const createLuaTool = (b: LuaToolBody) =>
  req<LuaTool>('/api/lua-tools', { method: 'POST', body: JSON.stringify(b) })

export const updateLuaTool = (id: string, b: LuaToolBody) =>
  req<LuaTool>(`/api/lua-tools/${id}`, { method: 'PUT', body: JSON.stringify(b) })

export const deleteLuaTool = (id: string) =>
  req<void>(`/api/lua-tools/${id}`, { method: 'DELETE' })
