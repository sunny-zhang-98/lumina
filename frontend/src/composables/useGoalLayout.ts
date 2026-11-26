// elkjs 布局封装：把节点/边喂给 elk.layered（LR 方向），返回带坐标的节点。
//
// 分层展开的信息（哪些节点该出现、边是 depend 还是挂靠）由调用方组装好，
// 这里只负责「算坐标」，不含业务语义。

import ELK from 'elkjs/lib/elk.bundled.js'

export interface LayoutNode {
  id: string
  /** 实测宽高（px）。不给就退回 opts 里的默认尺寸。 */
  width?: number
  height?: number
}

export interface LayoutEdge {
  source: string
  target: string
}

export interface PositionedNode {
  id: string
  x: number
  y: number
}

const elk = new ELK()

/** 一次布局：LR 分层，返回每个节点的中心/左上坐标。 */
export async function layoutLR(
  nodes: LayoutNode[],
  edges: LayoutEdge[],
  opts?: { nodeWidth?: number; nodeHeight?: number; layerGap?: number; nodeGap?: number },
): Promise<PositionedNode[]> {
  const width = opts?.nodeWidth ?? 180
  const height = opts?.nodeHeight ?? 60
  const graph = {
    id: 'root',
    layoutOptions: {
      'elk.algorithm': 'layered',
      'elk.direction': 'RIGHT',
      // 默认 NETWORK_SIMPLEX 会压缩层数，把所有无前置节点并进第 0 层、视觉全挤左边。
      // LONGEST_PATH 严格按「最长前置链 +1」分层。
      'elk.layered.layering.strategy': 'LONGEST_PATH',
      // 层内顺序贴近喂进来的原始顺序（方向、行动不因交叉最小化乱跳）。
      'elk.layered.crossingMinimization.strategy': 'LAYER_SWEEP',
      'elk.layered.considerModelOrder.strategy': 'PREFER_EDGES',
      'elk.layered.spacing.nodeNodeBetweenLayers': String(opts?.layerGap ?? 80),
      'elk.spacing.nodeNode': String(opts?.nodeGap ?? 40),
    },
    children: nodes.map((n) => ({
      id: n.id,
      width: n.width ?? width,
      height: n.height ?? height,
    })),
    edges: edges.map((e) => ({ id: `${e.source}->${e.target}`, sources: [e.source], targets: [e.target] })),
  }
  const res = await elk.layout(graph)
  return (res.children ?? []).map((c) => ({
    id: c.id,
    x: c.x ?? 0,
    y: c.y ?? 0,
  }))
}
