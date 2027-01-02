// 新建场景：只给名字，其余字段由后端填默认值（空场景：入口是一个 user_talk 节点）。

import { createScene } from '@/api/sop'

/** 场景名规则：和变量名一样 `^[A-Za-z_][A-Za-z0-9_]*$`（与后端 validate::is_valid_scene_name 一致）。 */
export const SCENE_NAME_RE = /^[A-Za-z_][A-Za-z0-9_]*$/

/** 场景名是否合法。 */
export function isValidSceneName(name: string): boolean {
  return SCENE_NAME_RE.test(name)
}

/** 新建场景（只给名字）。 */
export async function confirmSceneCreate(sop: string, name: string): Promise<void> {
  if (!isValidSceneName(name)) {
    throw new Error('场景名非法：只能用字母、数字、下划线，且不能以数字开头')
  }
  await createScene(sop, name)
}
