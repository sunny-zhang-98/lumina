// 流程（flow）的 API 封装：整图 + 节点 + 连线 + 运行态。
//
// **角色即流**：没有「流程列表」了。一张流挂在角色底下，路径是
// `/api/roles/{roleId}/flow`。旧版那些 `/api/flows` 的列表 / 新建 / 删除
// 全部消失 —— 新建流程 = 新建角色，删流程 = 删角色。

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

export type StepType = 'switch_mode' | 'send_command' | 'user_talk'

export interface FlowStep {
  id: string
  role_id: string
  type: StepType
  title: string
  /** 异构配置：switch_mode 是 { mode_id }，send_command 是一整套发送参数 */
  config: Record<string, unknown>
  created_at: string
}

export interface FlowConnect {
  id: string
  role_id: string
  source_step_id: string
  target_step_id: string
  label: string | null
}

/** 整张图：角色 + 节点 + 连线 + 起点。 */
export interface FlowGraph {
  role_id: string
  /** 起点节点。`null` = 这张流没配起点（纯对话角色）。 */
  start_step_id: string | null
  steps: FlowStep[]
  connects: FlowConnect[]
}

// ── 整图 ──

export function getFlow(roleId: string): Promise<FlowGraph> {
  return req<FlowGraph>(`/api/roles/${roleId}/flow`)
}

/** 目前只支持改 start 节点。`null` = 清空。 */
export function setStartStep(
  roleId: string,
  startStepId: string | null,
): Promise<{ ok: boolean }> {
  return req<{ ok: boolean }>(`/api/roles/${roleId}/flow`, {
    method: 'PUT',
    body: JSON.stringify({ start_step_id: startStepId }),
  })
}

// ── 节点 ──

export function createStep(
  roleId: string,
  body: { type: StepType; title?: string; config?: Record<string, unknown> },
): Promise<FlowStep> {
  return req<FlowStep>(`/api/roles/${roleId}/steps`, {
    method: 'POST',
    body: JSON.stringify(body),
  })
}

export function updateStep(
  stepId: string,
  body: { type?: StepType; title?: string; config?: Record<string, unknown> },
): Promise<FlowStep> {
  return req<FlowStep>(`/api/flows/steps/${stepId}`, {
    method: 'PUT',
    body: JSON.stringify(body),
  })
}

export function deleteStep(stepId: string): Promise<{ deleted: boolean }> {
  return req<{ deleted: boolean }>(`/api/flows/steps/${stepId}`, { method: 'DELETE' })
}

// ── 连线 ──

export function createConnect(
  roleId: string,
  body: { source_step_id: string; target_step_id: string; label?: string },
): Promise<FlowConnect> {
  return req<FlowConnect>(`/api/roles/${roleId}/connects`, {
    method: 'POST',
    body: JSON.stringify(body),
  })
}

export function updateConnect(
  connectId: string,
  body: { label?: string },
): Promise<FlowConnect> {
  return req<FlowConnect>(`/api/flows/connects/${connectId}`, {
    method: 'PUT',
    body: JSON.stringify(body),
  })
}

export function deleteConnect(connectId: string): Promise<{ deleted: boolean }> {
  return req<{ deleted: boolean }>(`/api/flows/connects/${connectId}`, { method: 'DELETE' })
}

// ── 运行态 ──

export interface FlowChoice {
  target_step_id: string
  label: string
  type: StepType
  title: string
}

export interface FlowRuntimeState {
  role_id?: string
  /** 当前所在节点。没有 = 这张流不存在（角色没配 start 节点）。 */
  current_step?: FlowStep | null
  choices?: FlowChoice[]
  history?: unknown[]
}

export function getFlowState(sessionId: string): Promise<FlowRuntimeState> {
  return req<FlowRuntimeState>(`/api/flows/state/${sessionId}`)
}

/** 启动某个角色的流。路径上的是角色 id —— 角色即流。 */
export function startFlow(roleId: string, sessionId: string): Promise<{ started: boolean }> {
  return req<{ started: boolean }>(`/api/roles/${roleId}/start`, {
    method: 'POST',
    body: JSON.stringify({ session_id: sessionId }),
  })
}

export function nextStep(sessionId: string, targetStepId: string): Promise<{ ok: boolean }> {
  return req<{ ok: boolean }>('/api/flows/next', {
    method: 'POST',
    body: JSON.stringify({ session_id: sessionId, target_step_id: targetStepId }),
  })
}
