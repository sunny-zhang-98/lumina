// 指令库：类型与请求。后端见 `src/api/instructions.rs`。

export interface Instruction {
  /** 历史挖掘候选没有 id（未入库） */
  id: number | null
  content: string
  note: string
  use_count: number
  last_used_at: string | null
  created_at: string | null
  /** true = 来自历史挖掘，只填入、不计次 */
  from_history?: boolean
}

export type SortKey = 'count' | 'last_used' | 'created'
export type SortOrder = 'asc' | 'desc'

async function req<T>(url: string, init?: RequestInit): Promise<T> {
  const resp = await fetch(url, {
    headers: { 'Content-Type': 'application/json' },
    ...init,
  })
  if (!resp.ok) throw new Error(`${url}: ${resp.status} ${await resp.text()}`)
  return resp.status === 204 ? (undefined as T) : ((await resp.json()) as T)
}

function qs(q: string, sort: SortKey, order: SortOrder, limit: number) {
  return `?q=${encodeURIComponent(q)}&sort=${sort}&order=${order}&limit=${limit}`
}

/** 管理页：列表 / 搜索已存指令。 */
export const listInstructions = (
  q = '',
  sort: SortKey = 'count',
  order: SortOrder = 'desc',
  limit = 200,
) => req<Instruction[]>('/api/instructions' + qs(q, sort, order, limit))

/** 输入框候选：已存指令 + 历史补位。 */
export const suggestInstructions = (q: string, limit = 10) =>
  req<Instruction[]>('/api/instructions/suggest' + qs(q, 'count', 'desc', limit))

export const createInstruction = (content: string, note = '') =>
  req<Instruction>('/api/instructions', {
    method: 'POST',
    body: JSON.stringify({ content, note }),
  })

export const updateInstruction = (id: number, patch: { content?: string; note?: string }) =>
  req<Instruction>(`/api/instructions/${id}`, {
    method: 'PATCH',
    body: JSON.stringify(patch),
  })

export const deleteInstruction = (id: number) =>
  req<{ ok: boolean }>(`/api/instructions/${id}`, { method: 'DELETE' })

/** 计一次使用（次数 +1，刷新上次使用时间）。 */
export const touchInstruction = (id: number) =>
  req<Instruction>(`/api/instructions/${id}/use`, { method: 'POST' })
