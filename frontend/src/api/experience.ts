// 经验系统 API 封装。与主系统 `chat.ts` 同样的风格：裸 fetch + 明确的错误抛出，
// 不做全局拦截。页面层负责把错误显示出来。

export interface ExpConclusion {
  id: number
  title: string
  description: string
  status: string
  created_at: string
  updated_at: string
  goal_id: number | null
  tags: string[]
}

export interface ExpStats {
  total_goals: number
  open_goals: number
  doing_goals: number
  done_goals: number
  total_conclusions: number
  verified_conclusions: number
  unverified_conclusions: number
}

export interface SearchResult {
  keyword: string
  goals: { score: number; entity: ExpGoalLike }[]
  conclusions: { score: number; entity: ExpConclusion }[]
}

/** 搜索命中的目标（只用到这几个字段）。 */
export interface ExpGoalLike {
  id: number
  title: string
  description: string
  status: string
}

/** 统一的 JSON 请求。非 2xx 时把后端返回的文本原样抛出，便于页面显示。 */
async function req<T>(url: string, init?: RequestInit): Promise<T> {
  const res = await fetch(url, {
    headers: { 'Content-Type': 'application/json' },
    ...init,
  })
  if (!res.ok) {
    const text = await res.text().catch(() => res.statusText)
    throw new Error(text || `HTTP ${res.status}`)
  }
  return res.json() as Promise<T>
}

export function fetchStats(): Promise<ExpStats> {
  return req<ExpStats>('/api/exp/stats')
}

export function fetchSearch(keyword: string): Promise<SearchResult> {
  return req<SearchResult>(`/api/exp/search?q=${encodeURIComponent(keyword)}`)
}

export function addConclusion(body: {
  title: string
  description?: string
  tags?: string[]
  goal_id?: number | null
}): Promise<{ id: number }> {
  return req<{ id: number }>('/api/exp/conclusions', {
    method: 'POST',
    body: JSON.stringify(body),
  })
}

export interface TagStat {
  id: number
  name: string
  conclusion_count: number
}

export function fetchTagStats(): Promise<TagStat[]> {
  return req<TagStat[]>('/api/exp/tags/stats')
}

export function deleteTag(id: number): Promise<{ ok: boolean }> {
  return req<{ ok: boolean }>(`/api/exp/tags/${id}`, { method: 'DELETE' })
}

// ── 详情 ──────────────────────────────────────────────────────────────────

export interface ConclusionDetail {
  conclusion: ExpConclusion
  goal: ExpGoalLike | null
}

export function fetchConclusionDetail(id: number): Promise<ConclusionDetail> {
  return req<ConclusionDetail>(`/api/exp/conclusions/${id}`)
}

export function fetchRecent(): Promise<{ goals: ExpGoalLike[]; conclusions: ExpConclusion[] }> {
  return req<{ goals: ExpGoalLike[]; conclusions: ExpConclusion[] }>('/api/exp/recent')
}

export function fetchTags(): Promise<string[]> {
  return req<string[]>('/api/exp/tags')
}

// ── 列表（带筛选） ─────────────────────────────────────────────────────────

export interface ListFilter {
  status?: string
  tag?: string
  q?: string
}

function buildQuery(filter?: ListFilter): string {
  if (!filter) return ''
  const parts: string[] = []
  if (filter.status) parts.push(`status=${encodeURIComponent(filter.status)}`)
  if (filter.tag) parts.push(`tag=${encodeURIComponent(filter.tag)}`)
  if (filter.q) parts.push(`q=${encodeURIComponent(filter.q)}`)
  return parts.length ? `?${parts.join('&')}` : ''
}

export function fetchConclusions(filter?: ListFilter): Promise<ExpConclusion[]> {
  return req<ExpConclusion[]>(`/api/exp/conclusions${buildQuery(filter)}`)
}

// ── 更新 / 删除 / 状态 ────────────────────────────────────────────────────

export interface EditBody {
  title: string
  description?: string
  /** 省略 = 不改标签 */
  tags?: string[]
  /** null = 清空所属目标，省略 = 不改 */
  goal_id?: number | null
}

export function editConclusion(id: number, body: EditBody): Promise<{ ok: boolean }> {
  return req<{ ok: boolean }>(`/api/exp/conclusions/${id}`, {
    method: 'PUT',
    body: JSON.stringify(body),
  })
}

export function setConclusionStatus(id: number, status: string): Promise<{ ok: boolean }> {
  return req<{ ok: boolean }>(`/api/exp/conclusions/${id}/status`, {
    method: 'POST',
    body: JSON.stringify({ status }),
  })
}

export function deleteConclusion(id: number): Promise<{ ok: boolean }> {
  return req<{ ok: boolean }>(`/api/exp/conclusions/${id}`, { method: 'DELETE' })
}
