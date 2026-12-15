import React from 'react';
import {
  FLOW_EDGES,
  FLOW_NODES,
  GRAPH_H,
  GRAPH_W,
  NODE_H,
  NODE_W,
  type GraphNode,
} from './flowGraph';
import {COLOR, NODE_TYPE} from '../theme';
import './FlowGraph.css';

// 流图 —— 弹窗里那张「从左到右」的图。
//
// 照抄 flowNode.css 的卡片形状：左边一条类型色的粗边、类型徽标 + 节点名、
// 第二行是预览（发指令放 content，调工具放工具名，用户对话没有预览）。
// 连线一律从左到右；同一列的两个节点竖着连。
//
// 类型色 unified 到 theme.ts 的 NODE_TYPE。

const byId = new Map(FLOW_NODES.map((n) => [n.id, n]));

/** 三次贝塞尔：从上一个节点的右边中点，弯到下一个节点的左边中点 */
const edgePath = (a: GraphNode, b: GraphNode): string => {
  if (a.x === b.x) {
    return `M ${a.x + NODE_W / 2} ${a.y + NODE_H} V ${b.y}`;
  }
  const x1 = a.x + NODE_W;
  const y1 = a.y + NODE_H / 2;
  const x2 = b.x - 6;
  const y2 = b.y + NODE_H / 2;
  // 控制点各落在水平中点，出线贴水平、进线也贴水平
  const dx = (x2 - x1) / 2;
  return `M ${x1} ${y1} C ${x1 + dx} ${y1}, ${x2 - dx} ${y2}, ${x2} ${y2}`;
};

export const FlowGraph: React.FC = () => (
  <div className="fg-root" style={{width: GRAPH_W, height: GRAPH_H}}>
    <svg className="fg-edges" width={GRAPH_W} height={GRAPH_H}>
      <defs>
        <marker
          id="fg-arrow"
          viewBox="0 0 10 10"
          refX="9"
          refY="5"
          markerWidth="6"
          markerHeight="6"
          orient="auto-start-reverse"
        >
          <path d="M 0 0 L 10 5 L 0 10 z" fill={COLOR.textFaint} />
        </marker>
      </defs>
      {FLOW_EDGES.map((e) => {
        const a = byId.get(e.from);
        const b = byId.get(e.to);
        if (!a || !b) return null;
        return (
          <path
            key={`${e.from}-${e.to}`}
            d={edgePath(a, b)}
            className="fg-edge"
            markerEnd="url(#fg-arrow)"
          />
        );
      })}
    </svg>

    {FLOW_NODES.map((n) => {
      const t =
        NODE_TYPE[n.type as keyof typeof NODE_TYPE] ?? {
          color: COLOR.textFaint,
          label: n.type,
        };
      return (
        <div
          key={n.id}
          className="fg-node"
          style={{
            left: n.x,
            top: n.y,
            width: NODE_W,
            height: NODE_H,
            borderLeftColor: t.color,
          }}
        >
          <div className="fg-title">
            <span
              className="fg-badge"
              style={{
                color: t.color,
                background: `${t.color}29`,
                borderColor: `${t.color}55`,
              }}
            >
              {t.label}
            </span>
            <span className="fg-name">{n.title}</span>
          </div>
          {n.preview ? <div className="fg-preview">{n.preview}</div> : null}
        </div>
      );
    })}
  </div>
);
