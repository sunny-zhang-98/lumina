// 本 SOP 的工具 / 策略 API 封装。

import { req } from './client'

export interface ToolItem {
  apiVersion: number
  name: string
  chinese_name: string
  group: string
  description: string
  parameters: Record<string, unknown>
  script: string
  tpl?: Record<string, unknown> | null
}

export type PolicyKind = 'danger' | 'blacklist' | 'whitelist'

export interface PolicyCase {
  params: Record<string, unknown>
  expect: string
}

export interface PolicyItem {
  apiVersion: number
  name: string
  tool: string
  chinese_name: string
  description: string
  kind: PolicyKind
  script: string
  cases: PolicyCase[]
}

const enc = encodeURIComponent

export function listTools(sop: string): Promise<ToolItem[]> {
  return req(`/api/sops/${enc(sop)}/tools`)
}

export function createTool(sop: string, spec: ToolItem): Promise<void> {
  return req(`/api/sops/${enc(sop)}/tools`, {
    method: 'POST',
    body: JSON.stringify(spec),
  })
}

export function updateTool(
  sop: string,
  name: string,
  spec: ToolItem,
  expectHash: string | null,
): Promise<void> {
  return req(`/api/sops/${enc(sop)}/tools/${enc(name)}`, {
    method: 'PUT',
    body: JSON.stringify({ ...spec, expect_hash: expectHash }),
  })
}

export function deleteTool(sop: string, name: string): Promise<void> {
  return req(`/api/sops/${enc(sop)}/tools/${enc(name)}`, { method: 'DELETE' })
}

export function listPolicies(sop: string): Promise<PolicyItem[]> {
  return req(`/api/sops/${enc(sop)}/policies`)
}

export function createPolicy(sop: string, spec: PolicyItem): Promise<void> {
  return req(`/api/sops/${enc(sop)}/policies`, {
    method: 'POST',
    body: JSON.stringify(spec),
  })
}

export function updatePolicy(
  sop: string,
  name: string,
  spec: PolicyItem,
  expectHash: string | null,
): Promise<void> {
  return req(`/api/sops/${enc(sop)}/policies/${enc(name)}`, {
    method: 'PUT',
    body: JSON.stringify({ ...spec, expect_hash: expectHash }),
  })
}

export function deletePolicy(sop: string, name: string): Promise<void> {
  return req(`/api/sops/${enc(sop)}/policies/${enc(name)}`, { method: 'DELETE' })
}

export function listToolInputs(tool: string, limit = 50): Promise<Record<string, unknown>[]> {
  return req(`/api/packs/tool-inputs?tool=${enc(tool)}&limit=${limit}`)
}
