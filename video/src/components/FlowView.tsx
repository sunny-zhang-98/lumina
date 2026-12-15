// 流视图：一张图。节点自带坐标，边用正交折线连，按脚本沿边走。
//
// 对应 DESIGN.md：
//   「你默认在一个用户节点上，你可以无限轮对话」
//   「此时这个节点后面可以跟 N 个指令节点」
//   「也可以是一个总结，加上一个清理节点，将删除窗口拉近到 20 轮会话前」
//
// 分支：一个节点多条出边，走哪条就是选哪条；没走的那条保持不动。
// 循环：边可以指回上游，回头的边绕左侧通道。
// 组件只认 (state, time)：走过 / 未走、入场全部按时差推算。
// 颜色全部取自 theme.ts。

import React from 'react';
import {interpolate} from 'remotion';
import {COLOR, EASE, FONT, NODE_COLOR, SIZE} from '../theme';
import {NODE_LABEL} from './NodeCard';

/** 比 NodeCard 的 NodeKind 少一个 scene：流里不出现「场景」 */
export type FlowKind = 'user' | 'mode' | 'instruction' | 'tool' | 'cleanup';

export type FlowNode = {
  id: string;
  kind: FlowKind;
  label: string;
  /** 副标题：参数、工具名、窗口设置 */
  sub?: string;
  /** 卡片左上角，相对流原点 */
  x: number;
  y: number;
  /** 「默认保留」角标，pin 之后才有 */
  pin?: {text: string; at: number};
  bornFrame: number;
  deadFrame?: number;
};

export type FlowEdge = {
  id: string;
  from: string;
  to: string;
  /** 走过这条边的时刻；没有 = 还没走，就一直淡着不动 */
  walkedAt?: number;
  bornFrame: number;
  /** 端点节点被撤掉时，边跟着淡出 */
  deadFrame?: number;
};

export type FlowState = {
  nodes: FlowNode[];
  edges: FlowEdge[];
  /** 当前所在节点 */
  current?: string;
};

export const KIND_COLOR: Record<FlowKind, string> = {
  user: NODE_COLOR.user,
  mode: NODE_COLOR.mode,
  instruction: NODE_COLOR.instruction,
  tool: NODE_COLOR.tool,
  cleanup: NODE_COLOR.cleanup,
};

export const FLOW_CARD = {w: 480, h: 80} as const;

/** 卡片之间的建议间距，场景排坐标时参考 */
export const FLOW_STEP = {x: 140, y: 116} as const;

/** 循环边绕出去的横向通道宽度 */
const LOOP_LANE = 60;
const FADE = 14;

const clamp01 = (v: number) => Math.min(1, Math.max(0, v));
const ease = (v: number) =>
  interpolate(clamp01(v), [0, 1], [0, 1], {easing: EASE.out});

/** 整张图的包围盒 */
export const measureFlow = (s: FlowState): {width: number; height: number} => {
  let width = 0;
  let height = 0;
  for (const n of s.nodes) {
    width = Math.max(width, n.x + FLOW_CARD.w);
    height = Math.max(height, n.y + FLOW_CARD.h);
  }
  return {width, height};
};

/**
 * 边的路径，三次贝塞尔。
 * 往下走：底中 → 顶中，控制点竖直拉开，出来是平滑的 S 弯。
 * 往上走（循环）：左侧中 → 左侧中，控制点甩到左边，一条向左鼓的大弧。
 */
const edgePath = (a: FlowNode, b: FlowNode): string => {
  if (b.y > a.y) {
    const sx = a.x + FLOW_CARD.w / 2;
    const sy = a.y + FLOW_CARD.h;
    const tx = b.x + FLOW_CARD.w / 2;
    const ty = b.y;
    const d = Math.max(50, (ty - sy) / 2);
    return `M ${sx} ${sy} C ${sx} ${sy + d}, ${tx} ${ty - d}, ${tx} ${ty}`;
  }

  const sy = a.y + FLOW_CARD.h / 2;
  const ty = b.y + FLOW_CARD.h / 2;
  const lane = Math.min(a.x, b.x) - LOOP_LANE;
  return `M ${a.x} ${sy} C ${lane} ${sy}, ${lane} ${ty}, ${b.x} ${ty}`;
};

export const FlowView: React.FC<{
  state: FlowState;
  /** 当前帧：和 state 里的 bornFrame / walkedAt 是同一套坐标 */
  time: number;
}> = ({state, time}) => {
  const {width, height} = measureFlow(state);
  const byId = new Map(state.nodes.map((n) => [n.id, n]));

  return (
    <div style={{position: 'relative', width, height}}>
      <svg
        width={width}
        height={height}
        style={{position: 'absolute', left: 0, top: 0, overflow: 'visible'}}
      >
        {state.edges.map((e) => {
          const a = byId.get(e.from);
          const b = byId.get(e.to);
          if (!a || !b) return null;

          const born = ease((time - e.bornFrame) / FADE);
          const dead =
            e.deadFrame === undefined ? 0 : ease((time - e.deadFrame) / FADE);
          const walked = e.walkedAt !== undefined;
          const walkP = walked ? ease((time - e.walkedAt!) / FADE) : 1;

          return (
            <path
              key={e.id}
              d={edgePath(a, b)}
              fill="none"
              pathLength={1}
              strokeDasharray={1}
              strokeDashoffset={walked ? 1 - walkP : 0}
              stroke={walked ? COLOR.accent : COLOR.border}
              strokeWidth={walked ? 2.5 : 2}
              strokeLinecap="round"
              opacity={born * (1 - dead)}
            />
          );
        })}
      </svg>

      {state.nodes.map((n) => {
        const inP = ease((time - n.bornFrame) / 16);
        const outAge = n.deadFrame === undefined ? -1 : time - n.deadFrame;
        const shrink = outAge < 0 ? 0 : ease((outAge - 6) / 16);
        const isCurrent = state.current === n.id;
        const color = KIND_COLOR[n.kind];
        const pinP = n.pin ? ease((time - n.pin.at) / FADE) : 0;

        return (
          <div
            key={n.id}
            style={{
              position: 'absolute',
              left: n.x,
              top: n.y,
              width: FLOW_CARD.w,
              height: Math.round(FLOW_CARD.h * (1 - shrink)),
              overflow: shrink > 0 ? 'hidden' : 'visible',
              opacity: inP * (1 - shrink),
              transform: `translateY(${Math.round((1 - inP) * 14)}px)`,
            }}
          >
            <div
              style={{
                width: FLOW_CARD.w,
                height: FLOW_CARD.h,
                boxSizing: 'border-box',
                borderRadius: 12,
                border: `1.5px solid ${isCurrent ? color : n.pin ? COLOR.accentGreen : COLOR.border}`,
                background: n.kind === 'user' ? `${color}12` : COLOR.panel,
                boxShadow: isCurrent ? `0 0 26px ${color}55` : 'none',
                display: 'flex',
                alignItems: 'center',
                overflow: 'hidden',
              }}
            >
              <div
                style={{
                  width: 3,
                  height: '100%',
                  flexShrink: 0,
                  background: color,
                  opacity: isCurrent ? 1 : 0.55,
                }}
              />
              <div style={{flex: 1, minWidth: 0, padding: '0 18px'}}>
                <div style={{display: 'flex', alignItems: 'baseline', gap: 10}}>
                  <span
                    style={{
                      fontFamily: FONT.mono,
                      fontSize: 13,
                      letterSpacing: 1,
                      color,
                      flexShrink: 0,
                    }}
                  >
                    {NODE_LABEL[n.kind]}
                  </span>
                  <span
                    style={{
                      fontSize: SIZE.text,
                      fontWeight: 600,
                      color: COLOR.text,
                      whiteSpace: 'nowrap',
                      overflow: 'hidden',
                      textOverflow: 'ellipsis',
                    }}
                  >
                    {n.label}
                  </span>
                </div>
                {n.sub ? (
                  <div
                    style={{
                      fontSize: 16,
                      color: COLOR.textDim,
                      marginTop: 3,
                      whiteSpace: 'nowrap',
                      overflow: 'hidden',
                      textOverflow: 'ellipsis',
                    }}
                  >
                    {n.sub}
                  </div>
                ) : null}
              </div>
              {n.pin ? (
                <div
                  style={{
                    flexShrink: 0,
                    marginRight: 14,
                    fontFamily: FONT.mono,
                    fontSize: 13,
                    color: COLOR.accentGreen,
                    border: `1px solid ${COLOR.accentGreen}`,
                    borderRadius: 6,
                    padding: '2px 8px',
                    opacity: pinP,
                  }}
                >
                  {n.pin.text}
                </div>
              ) : null}
            </div>
          </div>
        );
      })}
    </div>
  );
};
