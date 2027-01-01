// 新建场景的公共逻辑：`>` 手打（空场景）与「新建场景」弹窗（带字段）共用一个 PUT。
//
// 场景是空的：steps 为空 + entry 是 nil uuid。空场景合法（validate_scene 已放宽）。

import { putScene, type SceneSpec } from '@/api/sop'

/** 空场景的 entry 占位（空 steps 时后端不校验 entry）。 */
export const NIL_UUID = '00000000-0000-0000-0000-000000000000'

export interface NewSceneInput {
  /** 场景名（文件名），必填 */
  name: string
  title?: string | null
  /** 提示词（persona.layout）。空串 = 不填。 */
  prompt?: string
  tools?: Record<string, { auto_run: boolean; policies: string[] }>
  /** 直接引用的策略名 */
  policies?: string[]
  /** 继承的场景名 */
  extends?: string[]
  /** 只作父场景用：能被继承，不能入栈 */
  inherit_only?: boolean
  /** 场景级资源规则 */
  resources?: import('@/api/sop').ResourceRule[]
  /** 资源规则都没命中时的默认档位 */
  resource_default?: import('@/api/sop').ResourceMode
}

/** 按输入 PUT 一份空场景。`expectHash` 传 null（新建）。 */
export async function confirmSceneCreate(sop: string, input: NewSceneInput): Promise<void> {
  const prompt = input.prompt?.trim() ?? ''
  const spec: SceneSpec = {
    apiVersion: 2,
    name: input.name,
    title: input.title ?? null,
    persona: prompt ? { layout: prompt } : null,
    extends: input.extends ?? [],
    inherit_only: input.inherit_only ?? false,
    remove: [],
    tools: input.tools ?? {},
    policies: input.policies ?? [],
    resources: input.resources ?? [],
    resource_default: input.resource_default ?? 'ask',
    entry: NIL_UUID,
    steps: [],
  }
  await putScene(sop, input.name, spec, null)
}

/** 只给名字的快捷建空场景（`>` 手打不存在的场景时用）。 */
export function createEmptyScene(sop: string, name: string, title?: string | null): Promise<void> {
  return confirmSceneCreate(sop, { name, title: title ?? name })
}
