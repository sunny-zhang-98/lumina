// 经验图结构（灵感 / 目标）的 API 封装，从 `experience.ts` 分出。
// 与 `experience.ts` 同样的风格：裸 fetch + 明确抛错。

import type { ExpConclusion } from './experience'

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

// ── 灵感 / 目标（经验图结构，SeaORM 后端）────────────────────────────────

export interface ExpIdea {
  id: number
  content: string
  created_at: string
  updated_at: string
}

export interface ExpGoal {
  id: number
  title: string
  description: string
  /** open / doing / done / dropped */
  status: string
  /** 预期价值（越大越优先，仅用于排序） */
  expected_value: number
  /** 时间成本（小时） */
  time_cost: number
  /** 钱成本（元） */
  money_cost: number
  /** 嵌套父目标（null = 顶层） */
  parent_id: number | null
  /** 紧急度 / 重要度 / 难度（1-5，null = 非行动来源的节点） */
  urgency: number | null
  importance: number | null
  difficulty: number | null
  created_at: string
  updated_at: string
}

/** 图数据：当前层目标节点 + 依赖边 `[goal_id, depends_on_id]` + 面包屑。 */
export interface GoalGraph {
  /** 每个元素的 `child_count` = 直接子目标数 */
  goals: (ExpGoal & { child_count: number })[]
  edges: [number, number][]
  /** 从顶到当前层父级的祖先链 */
  breadcrumb: ExpGoal[]
  /** 当前层对应的目标（顶层时为 null） */
  current: ExpGoal | null
}

/** 目标的最小投影（就绪报告里用来指代「还差谁」）。 */
export interface GoalBrief {
  id: number
  title: string
  status: string
}

/** 可执行目标。`finish_only = true` 表示子目标已全完成，只剩把状态翻成 done。 */
export interface ReadyGoalItem {
  goal: ExpGoal
  finish_only: boolean
  /** 祖先链（从顶到父） */
  ancestors: GoalBrief[]
}

/** 被阻塞的目标：缺什么一并给出。 */
export interface BlockedGoalItem {
  goal: ExpGoal
  /** 还没完成的前置依赖（自身 + 祖先链上的） */
  missing_deps: GoalBrief[]
  /** 还没完成的直接子目标 */
  pending_children: GoalBrief[]
  ancestors: GoalBrief[]
}

export interface GoalReadyReport {
  ready: ReadyGoalItem[]
  blocked: BlockedGoalItem[]
}

// ── 灵感 ──

export function listIdeas(): Promise<{ ideas: ExpIdea[] }> {
  return req<{ ideas: ExpIdea[] }>('/api/exp/ideas')
}

export function createIdea(content: string): Promise<{ id: number }> {
  return req<{ id: number }>('/api/exp/ideas', {
    method: 'POST',
    body: JSON.stringify({ content }),
  })
}

export function discardIdea(id: number): Promise<{ ok: boolean }> {
  return req<{ ok: boolean }>(`/api/exp/ideas/${id}`, { method: 'DELETE' })
}

export function promoteIdea(
  id: number,
  body: { title?: string; description?: string; expected_value?: number },
): Promise<{ goal_id: number }> {
  return req<{ goal_id: number }>(`/api/exp/ideas/${id}/promote`, {
    method: 'POST',
    body: JSON.stringify(body),
  })
}

// ── 目标 ──

export function listGoals(): Promise<{ goals: ExpGoal[] }> {
  return req<{ goals: ExpGoal[] }>('/api/exp/goals')
}

/** 取某一层的图；`parentId` 省略 = 顶层。 */
export function getGoalGraph(parentId?: number | null): Promise<GoalGraph> {
  const q = parentId == null ? '' : `?parent_id=${parentId}`
  return req<GoalGraph>(`/api/exp/goals/graph${q}`)
}

/** 跨层的可执行 / 被阻塞目标清单（一张列表看全部层）。 */
export function getReadyGoals(): Promise<GoalReadyReport> {
  return req<GoalReadyReport>('/api/exp/goals/ready')
}

export function getGoal(
  id: number,
): Promise<{ goal: ExpGoal; conclusions: ExpConclusion[] }> {
  return req<{ goal: ExpGoal; conclusions: ExpConclusion[] }>(
    `/api/exp/goals/${id}`,
  )
}
export function createGoal(body: {
  title: string
  description?: string
  expected_value?: number
  time_cost?: number
  money_cost?: number
  parent_id?: number | null
  /** 三个度数（1-5） */
  urgency?: number | null
  importance?: number | null
  difficulty?: number | null
}): Promise<{ id: number }> {
  return req<{ id: number }>('/api/exp/goals', {
    method: 'POST',
    body: JSON.stringify(body),
  })
}

export function updateGoal(
  id: number,
  body: {
    title: string
    description?: string
    expected_value?: number
    time_cost?: number
    money_cost?: number
    /** 换父级；显式传 null 表示移到顶层，省略则不动 */
    parent_id?: number | null
    /** 三个度数；显式传 null 清空，省略则不动 */
    urgency?: number | null
    importance?: number | null
    difficulty?: number | null
  },
): Promise<{ ok: boolean }> {
  return req<{ ok: boolean }>(`/api/exp/goals/${id}`, {
    method: 'PUT',
    body: JSON.stringify(body),
  })
}

export function setGoalStatus(id: number, status: string): Promise<{ ok: boolean }> {
  return req<{ ok: boolean }>(`/api/exp/goals/${id}/status`, {
    method: 'PATCH',
    body: JSON.stringify({ status }),
  })
}

export function deleteGoal(id: number): Promise<{ ok: boolean }> {
  return req<{ ok: boolean }>(`/api/exp/goals/${id}`, { method: 'DELETE' })
}

export function addGoalDep(id: number, dependsOnId: number): Promise<{ ok: boolean }> {
  return req<{ ok: boolean }>(`/api/exp/goals/${id}/deps`, {
    method: 'POST',
    body: JSON.stringify({ depends_on_id: dependsOnId }),
  })
}

export function setGoalParent(id: number, parentId: number | null): Promise<{ ok: boolean }> {
  return req<{ ok: boolean }>(`/api/exp/goals/${id}/parent`, {
    method: 'PATCH',
    body: JSON.stringify({ parent_id: parentId }),
  })
}

export function promoteGoalSibling(id: number): Promise<{ ok: boolean }> {
  return req<{ ok: boolean }>(`/api/exp/goals/${id}/promote-sibling`, { method: 'POST' })
}

export function removeGoalDep(id: number, dependsOnId: number): Promise<{ ok: boolean }> {
  return req<{ ok: boolean }>(`/api/exp/goals/${id}/deps/${dependsOnId}`, { method: 'DELETE' })
}

// ── 资本 ──

export interface ExpCapital {
  id: number
  title: string
  description: string
  /** pending（未获得）/ acquired（已获得） */
  status: string
  created_at: string
  updated_at: string
}

export function listCapitals(): Promise<{ capitals: ExpCapital[] }> {
  return req<{ capitals: ExpCapital[] }>('/api/exp/capitals')
}

export function createCapital(body: { title: string; description?: string }): Promise<{ capital_id: number }> {
  return req<{ capital_id: number }>('/api/exp/capitals', { method: 'POST', body: JSON.stringify(body) })
}

export function updateCapital(
  id: number,
  body: { title: string; description?: string },
): Promise<{ ok: boolean }> {
  return req<{ ok: boolean }>(`/api/exp/capitals/${id}`, { method: 'PUT', body: JSON.stringify(body) })
}

export function setCapitalStatus(id: number, status: string): Promise<{ ok: boolean }> {
  return req<{ ok: boolean }>(`/api/exp/capitals/${id}/status`, {
    method: 'PATCH',
    body: JSON.stringify({ status }),
  })
}

export function deleteCapital(id: number): Promise<{ ok: boolean }> {
  return req<{ ok: boolean }>(`/api/exp/capitals/${id}`, { method: 'DELETE' })
}
