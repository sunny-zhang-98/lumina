// v2 情景模式 / 包 API 封装。

async function req<T>(url: string, init?: RequestInit): Promise<T> {
  const res = await fetch(url, {
    headers: { 'Content-Type': 'application/json' },
    ...init,
  })
  if (!res.ok) {
    const text = await res.text().catch(() => res.statusText)
    throw Object.assign(new Error(text || `HTTP ${res.status}`), { status: res.status })
  }
  if (res.status === 204) return undefined as T
  return res.json() as Promise<T>
}

// ── 与后端 `src/sop/spec_v2.rs` 对应 ──────────────────────────────────────

export type StepTypeV2 = 'user_talk' | 'send_command' | 'tool_call'

export interface NextV2 {
  scene?: string | null
  node?: string | null
}

export interface StepNodeV2 {
  id: string
  type: StepTypeV2
  title: string
  config: Record<string, unknown>
  next: NextV2[]
  position?: { x: number; y: number }
}

export interface ToolGrantV2 {
  auto_run: boolean
  /** "包名/策略名"。 */
  policies: string[]
}

export interface SceneUsesV2 {
  tools: string[]
  policies: string[]
}

export interface SceneSpecV2 {
  apiVersion: number
  name: string
  title?: string | null
  persona?: { layout: string } | null
  uses: SceneUsesV2
  tools: Record<string, ToolGrantV2>
  entry: string
  steps: StepNodeV2[]
}

export interface SceneMetaV2 {
  name: string
  title: string | null
  node_count: number
  is_entry: boolean
}

// ── SOP 壳（v2） ──

export interface RequiresV2 {
  tools: string[]
  policies: string[]
}

export interface SopSpecV2 {
  apiVersion: number
  name: string
  title?: string | null
  description?: string | null
  version?: string | null
  prompt: { layout: string }
  default_model?: string | null
  meta_tools: boolean
  enable_invoke: boolean
  enable_request: boolean
  entry_scene: string
  requires: RequiresV2
  scripts?: Record<string, unknown>
}

export interface SopDetailV2 {
  name: string
  ok: boolean
  path: string
  title: string | null
  description: string | null
  version: string | null
  prompt: string | null
  entry_scene: string | null
  requires: RequiresV2
  scenes: SceneMetaV2[]
  spec: SopSpecV2 | null
  fingerprint: string | null
  errors: string[]
}

export function getSopDetailV2(name: string): Promise<SopDetailV2> {
  return req(`/api/sops/${encodeURIComponent(name)}`)
}

export function putSopV2(name: string, spec: SopSpecV2, expectHash: string | null): Promise<void> {
  return req(`/api/sops/${encodeURIComponent(name)}`, {
    method: 'PUT',
    body: JSON.stringify({ spec, expect_hash: expectHash }),
  })
}

export interface SopMetaPatchV2 {
  title: string
  prompt: string
  description: string
  entry_scene: string
  requires: RequiresV2
  meta_tools: boolean
  enable_invoke: boolean
  enable_request: boolean
  default_model: string
  expect_hash?: string | null
}

export function patchSopMetaV2(
  name: string,
  patch: SopMetaPatchV2,
  expectHash: string | null,
): Promise<{ saved: boolean; name: string }> {
  return req(`/api/sops/${encodeURIComponent(name)}/meta`, {
    method: 'PATCH',
    body: JSON.stringify({ ...patch, expect_hash: expectHash }),
  })
}

// ── 包 ──

export type PackScope = 'global' | 'private'
export type PackKind = 'tools' | 'policies'

export interface PackMetaV2 {
  name: string
  kind: PackKind
  description: string
}

// ── scene API ──

export interface SceneSopMetaV2 {
  name: string
  title: string | null
  scene_count: number
}

export function listSopsV2(): Promise<SceneSopMetaV2[]> {
  return req('/api/scenes')
}

export function listScenes(sop: string): Promise<SceneMetaV2[]> {
  return req(`/api/scenes/${encodeURIComponent(sop)}`)
}

export function getScene(sop: string, scene: string): Promise<SceneSpecV2> {
  return req(`/api/scenes/${encodeURIComponent(sop)}/${encodeURIComponent(scene)}`)
}

export function putScene(
  sop: string,
  scene: string,
  spec: SceneSpecV2,
  expectHash: string | null,
): Promise<void> {
  return req(`/api/scenes/${encodeURIComponent(sop)}/${encodeURIComponent(scene)}`, {
    method: 'PUT',
    body: JSON.stringify({ spec, expect_hash: expectHash }),
  })
}

export function deleteScene(sop: string, scene: string): Promise<void> {
  return req(`/api/scenes/${encodeURIComponent(sop)}/${encodeURIComponent(scene)}`, {
    method: 'DELETE',
  })
}

// ── pack API ──

function packQuery(sop?: string): string {
  return sop ? `?sop=${encodeURIComponent(sop)}` : ''
}

export function listPacks(
  scope: PackScope,
  kind: PackKind,
  sop?: string,
): Promise<PackMetaV2[]> {
  return req(
    `/api/packs?scope=${scope}&kind=${kind}${sop ? `&sop=${encodeURIComponent(sop)}` : ''}`,
  )
}

export function getPack(
  scope: PackScope,
  kind: PackKind,
  name: string,
  sop?: string,
): Promise<Record<string, unknown>> {
  return req(
    `/api/packs/${scope}/${kind}/${encodeURIComponent(name)}${packQuery(sop)}`,
  )
}

export function putPack(
  scope: PackScope,
  kind: PackKind,
  name: string,
  spec: Record<string, unknown>,
  expectHash: string | null,
  sop?: string,
): Promise<void> {
  return req(
    `/api/packs/${scope}/${kind}/${encodeURIComponent(name)}${packQuery(sop)}`,
    {
      method: 'PUT',
      body: JSON.stringify({ spec, expect_hash: expectHash }),
    },
  )
}

export function deletePack(
  scope: PackScope,
  kind: PackKind,
  name: string,
  sop?: string,
): Promise<void> {
  return req(
    `/api/packs/${scope}/${kind}/${encodeURIComponent(name)}${packQuery(sop)}`,
    { method: 'DELETE' },
  )
}

// ── v2 流程运行时 ──

export interface V2FlowChoice {
  target_scene: string
  target_step_id: string
  label: string
  type: StepTypeV2
  title: string
}

export interface V2FlowState {
  scene?: string
  current_step?: {
    id: string
    type: StepTypeV2
    title: string
    config: Record<string, unknown>
  } | null
  choices?: V2FlowChoice[]
  is_user_talk?: boolean
}

export function getV2FlowState(sessionId: string): Promise<V2FlowState> {
  return req(`/api/v2/flows/state/${sessionId}`)
}

export function v2NextStep(
  sessionId: string,
  targetScene: string,
  targetStepId: string,
): Promise<{ ok: boolean }> {
  return req('/api/v2/flows/next', {
    method: 'POST',
    body: JSON.stringify({
      session_id: sessionId,
      target_scene: targetScene,
      target_step_id: targetStepId,
    }),
  })
}

export function v2SubmitFlowInput(sessionId: string, text: string): Promise<{ ok: boolean }> {
  return req('/api/v2/flows/input', {
    method: 'POST',
    body: JSON.stringify({ session_id: sessionId, text }),
  })
}

export function v2EnterScene(sessionId: string, scene: string): Promise<{ ok: boolean }> {
  return req('/api/v2/flows/enter', {
    method: 'POST',
    body: JSON.stringify({ session_id: sessionId, scene }),
  })
}
