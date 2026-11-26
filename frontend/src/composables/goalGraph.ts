/**
 * 目标图的纯计算：折叠隐藏集合、折叠后的补边、专注集、节点尺寸测量。
 *
 * 这里不碰 Vue 响应式，只吃参数、吐结果 —— 便于单测，也让视图只负责串接线。
 * 依赖边语义统一为 `deps: goalId → [它依赖的 goalId]`。
 */

/** 依赖边邻接表：`goalId → 它依赖的节点`。 */
export type DepMap = Map<number, number[]>

/** 节点实测尺寸。 */
export interface Size {
  width: number
  height: number
}

/** 节点没量到尺寸时的估算值（按 id 首字母区分目标 / 行动）。 */
export const FALLBACK_SIZE: Record<string, Size> = {
  g: { width: 180, height: 40 },
  a: { width: 140, height: 44 },
}

/** 把 `[goal, dependsOn]` 边列表压成邻接表。 */
export function buildDepMap(edges: [number, number][]): DepMap {
  const deps: DepMap = new Map()
  for (const [goalId, dependsOn] of edges) {
    deps.set(goalId, [...(deps.get(goalId) ?? []), dependsOn])
  }
  return deps
}

/** 某节点沿依赖边向上的完整闭包（不含自身）。 */
function upstreamClosure(start: number, deps: DepMap): Set<number> {
  const seen = new Set<number>()
  const stack = [...(deps.get(start) ?? [])]
  while (stack.length) {
    const id = stack.pop()!
    if (seen.has(id)) continue
    seen.add(id)
    stack.push(...(deps.get(id) ?? []))
  }
  return seen
}

/**
 * 折叠造成的隐藏集合。
 *
 * 规则：折叠点 A 的直接前置，凡是没有别的可见节点直接依赖的，就连同它们的上游
 * 一起藏起来。共用前置必须留着，否则别的路径会断。
 */
export function hiddenByCollapse(
  goalIds: Set<number>,
  deps: DepMap,
  collapsed: Set<number>,
  focusActive: boolean,
): Set<number> {
  // 专注模式下不折叠：专注集已经很小，再把上游收起来会只剩一个点
  if (focusActive) return new Set()

  /** 除折叠点之外，还有谁直接依赖它。 */
  const sharedByOthers = (target: number): boolean =>
    [...goalIds].some((id) => !collapsed.has(id) && (deps.get(id) ?? []).includes(target))

  const hidden = new Set<number>()
  for (const id of collapsed) {
    if (!goalIds.has(id)) continue
    for (const up of deps.get(id) ?? []) {
      if (sharedByOthers(up)) continue
      hidden.add(up)
      for (const far of upstreamClosure(up, deps)) hidden.add(far)
    }
  }
  return hidden
}

/**
 * 从被折叠藏起来的前置出发，向上找仍可见的祖先（用于补直达边）。
 * 返回空数组 = 这条路径整条都在折叠区域里，不画边。
 */
export function outermostVisible(
  start: number,
  visibleIds: Set<number>,
  deps: DepMap,
): number[] {
  const out = new Set<number>()
  const seen = new Set<number>()
  const stack = [start]
  while (stack.length) {
    const id = stack.pop()!
    if (seen.has(id)) continue
    seen.add(id)
    if (visibleIds.has(id)) {
      out.add(id)
      continue
    }
    stack.push(...(deps.get(id) ?? []))
  }
  return [...out]
}

/** 专注集：根节点 + 它的全部上游。`root` 为 null 时返回 null（= 不过滤）。 */
export function focusSet(deps: DepMap, root: number | null): Set<number> | null {
  if (root === null) return null
  const out = new Set<number>([root])
  const stack = [root]
  while (stack.length) {
    const id = stack.pop()!
    for (const up of deps.get(id) ?? []) {
      if (out.has(up)) continue
      out.add(up)
      stack.push(up)
    }
  }
  return out
}

/**
 * 量画布上每个节点的真实外框尺寸，写进 `measured`（就地更新并清掉已消失的节点）。
 *
 * 用 offsetWidth/offsetHeight：getBoundingClientRect 会被画布 scale 变换污染，
 * 缩放后量到的是缩放尺寸，喂给 ELK 会导致间距时宽时窄、甚至重叠。
 */
export function measureNodes(
  canvas: ParentNode | null,
  measured: Map<string, Size>,
): void {
  if (!canvas) return
  const seen = new Set<string>()
  canvas.querySelectorAll<HTMLElement>('.vue-flow__node').forEach((el) => {
    const id = el.dataset.id
    if (!id) return
    const w = el.offsetWidth
    const h = el.offsetHeight
    if (w > 0 && h > 0) {
      measured.set(id, { width: w, height: h })
      seen.add(id)
    }
  })
  // 清掉已不在画布上的节点，避免残留尺寸干扰后续布局。
  for (const id of [...measured.keys()]) if (!seen.has(id)) measured.delete(id)
}
