// 工具策略：类型与请求。后端见 `src/api/policies.rs`。

export type PolicyKind = 'danger' | 'blacklist' | 'whitelist'

/** danger 用 safe/risky；blacklist / whitelist 用 pass/ask/deny。 */
export type Expect = 'pass' | 'ask' | 'deny' | 'safe' | 'risky'

export interface Policy {
  id: string
  name: string
  /** 归属工具名，如 fs.run_command */
  tool: string
  kind: PolicyKind
  script: string
  created_at: string
}

export interface PolicyCase {
  id: string
  policy_id: string
  params: unknown
  expect: Expect
  source: string
  created_at: string
}

export interface PolicyEntry {
  policy: Policy
  cases: PolicyCase[]
}

export interface CaseResult {
  case_id: string
  params: unknown
  expect: Expect
  actual: string
  reason: string
  ok: boolean
}

export interface TestReport {
  total: number
  passed: number
  all_passed: boolean
  results: CaseResult[]
}

export interface PolicyBody {
  name: string
  tool: string
  kind: PolicyKind
  script: string
  cases?: { params: unknown; expect: Expect }[]
  /** PUT 时是否用 cases 覆盖已有用例；不传则不动用例 */
  replace_cases?: boolean
}

async function req<T>(url: string, init?: RequestInit): Promise<T> {
  const resp = await fetch(url, {
    headers: { 'Content-Type': 'application/json' },
    ...init,
  })
  if (!resp.ok) throw new Error(`${url}: ${resp.status} ${await resp.text()}`)
  return resp.status === 204 ? (undefined as T) : ((await resp.json()) as T)
}

export const listPolicies = (tool?: string) =>
  req<PolicyEntry[]>('/api/policies' + (tool ? `?tool=${encodeURIComponent(tool)}` : ''))

export const createPolicy = (b: PolicyBody) =>
  req<Policy>('/api/policies', { method: 'POST', body: JSON.stringify(b) })

export const updatePolicy = (id: string, b: PolicyBody) =>
  req<Policy>(`/api/policies/${id}`, { method: 'PUT', body: JSON.stringify(b) })

export const deletePolicy = (id: string) => req<void>(`/api/policies/${id}`, { method: 'DELETE' })

export const addCase = (policyId: string, c: { params: unknown; expect: Expect }) =>
  req<PolicyCase>(`/api/policies/${policyId}/cases`, { method: 'POST', body: JSON.stringify(c) })

export const updateCase = (caseId: string, c: { params?: unknown; expect?: Expect }) =>
  req<PolicyCase>(`/api/policies/cases/${caseId}`, { method: 'PUT', body: JSON.stringify(c) })

export const deleteCase = (caseId: string) =>
  req<void>(`/api/policies/cases/${caseId}`, { method: 'DELETE' })

export const testPolicy = (id: string) => req<TestReport>(`/api/policies/${id}/test`, { method: 'POST' })

/** 某工具最近的真实调用参数（从消息历史里捞），用于挑成用例。 */
export const listHistoryInputs = (tool: string, limit = 50) =>
  req<unknown[]>(`/api/policies/history-inputs?tool=${encodeURIComponent(tool)}&limit=${limit}`)
