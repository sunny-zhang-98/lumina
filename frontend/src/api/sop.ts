// SOP 壳与情景模式（scene）的 API 封装。

import { req } from './client'

// ── scene 类型 ──

export type StepType = 'user_talk' | 'send_command' | 'tool_call'

export interface NextStep {
  scene?: string | null
  node?: string | null
}

export interface SceneStep {
  id: string
  type: StepType
  title: string
  config: Record<string, unknown>
  next: NextStep[]
  position?: { x: number; y: number }
}

export interface ToolGrant {
  auto_run: boolean
  /** 绑定的策略名（本 SOP 的 policies/）。 */
  policies: string[]
}

/** 资源操作：读 / 新建 / 改 / 删。 */
export type ResourceAccess = 'read' | 'create' | 'update' | 'delete'

/** 资源命中的处理档位。deny 是真拒绝，risky 是危险询问。 */
export type ResourceMode = 'allow' | 'ask' | 'risky' | 'deny'

/** 场景级资源规则（内联定义，继承时叠加）。 */
export interface ResourceRule {
  /** glob 列表，匹配资源值（如文件路径）。`!` 开头是排除项。 */
  match: string[]
  /** 只对哪些操作生效。空 = 全部。 */
  access: ResourceAccess[]
  /** 规则表**顺序优先**：命中时自上而下第一条生效。 */
  mode: ResourceMode
  reason: string
}

export interface SceneSpec {
  apiVersion: number
  name: string
  title?: string | null
  persona?: { layout: string } | null
  /** 继承的其他场景名。 */
  extends: string[]
  /** 只作父场景用：能被继承，不能入栈。 */
  inherit_only?: boolean
  /** 从继承结果里删掉的名字。 */
  remove: string[]
  tools: Record<string, ToolGrant>
  /** 直接引用的策略名。 */
  policies: string[]
  /** 场景级资源规则（内联，见 ResourceRule）。 */
  resources?: ResourceRule[]
  /** 资源规则全部未命中时的默认档位；不填按 ask。 */
  resource_default?: ResourceMode | null
  entry: string
  steps: SceneStep[]
}

export interface SceneStepMeta {
  id: string
  title: string
  type: StepType
}

export interface SceneMeta {
  name: string
  title: string | null
  node_count: number
  is_entry: boolean
  /** 只作父场景用：能被 extends 继承，但不能入栈。 */
  inherit_only: boolean
  /** 场景里的流链（按 steps 顺序）。 */
  chain: SceneStepMeta[]
}


// ── SOP 壳类型 ──

export interface SopSpec {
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
}

export interface SopDetail {
  name: string
  ok: boolean
  path: string
  title: string | null
  description: string | null
  version: string | null
  prompt: string | null
  entry_scene: string | null
  scenes: SceneMeta[]
  spec: SopSpec | null
  fingerprint: string | null
  errors: string[]
}

export function getSopDetail(name: string): Promise<SopDetail> {
  return req(`/api/sops/${encodeURIComponent(name)}`)
}

export function putSop(name: string, spec: SopSpec, expectHash: string | null): Promise<void> {
  return req(`/api/sops/${encodeURIComponent(name)}`, {
    method: 'PUT',
    body: JSON.stringify({ spec, expect_hash: expectHash }),
  })
}

export interface SopMetaPatch {
  title: string
  prompt: string
  description: string
  entry_scene: string
  meta_tools: boolean
  enable_invoke: boolean
  enable_request: boolean
  default_model: string
  expect_hash?: string | null
}

export function patchSopMeta(
  name: string,
  patch: SopMetaPatch,
  expectHash: string | null,
): Promise<{ saved: boolean; name: string }> {
  return req(`/api/sops/${encodeURIComponent(name)}/meta`, {
    method: 'PATCH',
    body: JSON.stringify({ ...patch, expect_hash: expectHash }),
  })
}

// ── scene API ──

export interface SceneSopMeta {
  name: string
  title: string | null
  scene_count: number
  ok: boolean
  errors: string[]
}

export function listSops(): Promise<SceneSopMeta[]> {
  return req('/api/sops')
}

export function listScenes(sop: string): Promise<SceneMeta[]> {
  return req(`/api/scenes/${encodeURIComponent(sop)}`)
}

export function getScene(sop: string, scene: string): Promise<SceneSpec> {
  return req(`/api/scenes/${encodeURIComponent(sop)}/${encodeURIComponent(scene)}`)
}

export function putScene(
  sop: string,
  scene: string,
  spec: SceneSpec,
  expectHash: string | null,
): Promise<void> {
  return req(`/api/scenes/${encodeURIComponent(sop)}/${encodeURIComponent(scene)}`, {
    method: 'PUT',
    body: JSON.stringify({ spec, expect_hash: expectHash }),
  })
}

export type DeleteMode = 'self' | 'cascade'

export function deleteStep(sop: string, stepId: string, mode: DeleteMode = 'cascade'): Promise<void> {
  const qs = new URLSearchParams({ mode })
  return req(
    `/api/sops/${encodeURIComponent(sop)}/steps/${encodeURIComponent(stepId)}?${qs.toString()}`,
    {
      method: 'DELETE',
    },
  )
}

export function deleteScene(sop: string, scene: string): Promise<void> {
  return req(`/api/scenes/${encodeURIComponent(sop)}/${encodeURIComponent(scene)}`, {
    method: 'DELETE',
  })
}

export function renameScene(sop: string, scene: string, to: string): Promise<void> {
  return req(`/api/scenes/${encodeURIComponent(sop)}/${encodeURIComponent(scene)}/rename`, {
    method: 'POST',
    body: JSON.stringify({ to }),
  })
}

export function deleteSop(name: string): Promise<void> {
  return req(`/api/sops/${encodeURIComponent(name)}`, { method: 'DELETE' })
}
