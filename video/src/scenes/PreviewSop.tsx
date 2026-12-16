// 预览 1/5：SOP 流 —— 一张静态 SVG 流程图，按帧自己平移。
//
// 结构：
//   开始（用户节点）        ← 三条分支（切模式 → 读模块文档）
//   需求沟通（用户节点）    ← 三条选项
//   开发完成（用户节点）    ← 三条收尾
//   主链：开始 → 切只读 → 读文档 → 需求沟通 → 确认需求 → 清理 → 切自动开发 → 改代码 → 跑测试 → 开发完成
//
// 全部是纯函数：frame → 节点位置 / 高亮 / 连线。不用 ReactFlow 的视口，
// 不用任何内部 store —— 拖帧来回都一样。
// 节奏：每步 45 帧。

import React from 'react';
import {AbsoluteFill, useCurrentFrame} from 'remotion';
import {COLOR, FONT, NODE_TYPE} from '../theme';
import {hexA, ease} from '../components/PreviewShell';

const lerp = (a: number, b: number, t: number) => Math.round(a + (b - a) * t);

// ── 尺寸 ─────────────────────────────────────────────────────────────────

const NW = 280;
const NH = 116;
const STEP_X = 344;
const ROW_H = 152;

/** 画布（世界坐标）尺寸 —— 一张大图，窗口在上面平移 */
const W = 4000;
const H = 700;

// ── 节点数据 ─────────────────────────────────────────────────────────────

type NodeT = {title: string; sub: string; type: keyof typeof NODE_TYPE};

const N = (title: string, sub: string, type: NodeT['type']): NodeT => ({title, sub, type});

/** 主链 */
const MAIN: NodeT[] = [
  N('开始', '挑一个要改的模块', 'user_talk'), // 0
  N('切到只读模式', '视频模块', 'switch_mode'), // 1
  N('读视频模块文档', 'fs_read_file', 'tool_call'), // 2
  N('需求沟通', '你想让它怎么改', 'user_talk'), // 3
  N('确认需求', '需求已确认，开始开发', 'send_command'), // 4
  N('清理过程信息', '窗口拉近到本轮', 'prune'), // 5
  N('切到自动开发', '该模块自动开发', 'switch_mode'), // 6
  N('改对应模块的代码', '按载入的文档改', 'send_command'), // 7
  N('跑测试', 'fs_run_command', 'tool_call'), // 8
  N('开发完成', '接下来做什么', 'user_talk'), // 9
];

/** 三组分支：挂在主链第 0 / 3 / 9 列 */
const BRANCHES: {at: number; rows: NodeT[][]}[] = [
  {
    at: 0,
    rows: [
      [N('切到只读模式', '视频模块', 'switch_mode'), N('读视频模块文档', 'fs_read_file', 'tool_call')],
      [N('切到只读模式', '流程模块', 'switch_mode'), N('读流程模块文档', 'fs_read_file', 'tool_call')],
      [N('切到只读模式', '经验模块', 'switch_mode'), N('读经验模块文档', 'fs_read_file', 'tool_call')],
    ],
  },
  {
    at: 3,
    rows: [
      [N('确认需求', '需求已确认，开始开发', 'send_command')],
      [N('重新审查项目规范', '再对一遍规范', 'send_command')],
      [N('再调查一遍', '去查一下', 'send_command')],
    ],
  },
  {
    at: 9,
    rows: [
      [N('总结这次改动', '改了哪些文件', 'send_command')],
      [N('再跑一遍测试', 'fs_run_command', 'tool_call')],
      [N('沉淀到经验', '记进经验库', 'prune')],
    ],
  },
];

// ── 节点 id 表 ───────────────────────────────────────────────────────────

const DATA = new Map<string, NodeT>();
const mainIds = MAIN.map((n, i) => {
  const id = `m${i}`;
  DATA.set(id, n);
  return id;
});

/** 每条分支：挂主链第几列、每行的节点 id */
const layouts = BRANCHES.map((g, gi) => ({
  at: g.at,
  rows: g.rows.map((nodes, ri) =>
    nodes.map((n, ni) => {
      const id = `b${gi}-${ri}-${ni}`;
      DATA.set(id, n);
      return id;
    }),
  ),
}));

// ── 位置（纯函数，不依赖任何状态） ────────────────────────────────────────

const mainPos = (i: number) => ({x: i * STEP_X, y: 0});
const branchPos = (at: number, ri: number, ni: number) => ({
  x: (at + 1 + ni) * STEP_X,
  y: (1 + ri) * ROW_H,
});

// ── 时间线 ───────────────────────────────────────────────────────────────

const BEAT = 24;
const INTRO = 60;
const HEAD_MOVE = 26;

type Step = {kind: 'chain'; col: number} | {kind: 'branch'; gi: number};

const STEPS: Step[] = [
  {kind: 'chain', col: 0},
  {kind: 'branch', gi: 0},
  {kind: 'chain', col: 1},
  {kind: 'chain', col: 2},
  {kind: 'chain', col: 3},
  {kind: 'branch', gi: 1},
  {kind: 'chain', col: 4},
  {kind: 'chain', col: 5},
  {kind: 'chain', col: 6},
  {kind: 'chain', col: 7},
  {kind: 'chain', col: 8},
  {kind: 'chain', col: 9},
  {kind: 'branch', gi: 2},
];

export const PREVIEW_SOP_FRAMES = INTRO + HEAD_MOVE + STEPS.length * BEAT;

/** 每一步的焦点列：chain 用它的 col；branch 用它挂的那一列 */
const stepFocus: number[] = STEPS.map((s) =>
  s.kind === 'chain' ? s.col : BRANCHES[s.gi].at,
);

// ── 开场三行 ─────────────────────────────────────────────────────────────

const HEADLINE_LINES = [
  '在 Lumina 里，SOP 流是核心的驱动机制',
  '你可以用它打造任何你想要的 Agent 循环',
  '而不用写一行代码',
];

// ── 每帧要画的东西（纯函数） ──────────────────────────────────────────────

type Drawn = {
  id: string;
  x: number;
  y: number;
  d: NodeT;
  active: boolean;
  done: boolean;
  op: number;
};

const drawnNodes = (stepIdx: number): Drawn[] => {
  const focus = stepFocus[stepIdx];
  const cur = STEPS[stepIdx];
  const curBranch = cur.kind === 'branch' ? cur.gi : -1;

  // 到这一步为止已经展开过的分支
  const opened = new Set<number>();
  STEPS.slice(0, stepIdx + 1).forEach((s) => {
    if (s.kind === 'branch') opened.add(s.gi);
  });

  const out: Drawn[] = [];

  // 主链
  mainIds.forEach((id, i) => {
    const {x, y} = mainPos(i);
    out.push({
      id,
      x,
      y,
      d: DATA.get(id)!,
      active: i === focus,
      done: i < focus,
      op: 1,
    });
  });

  // 分支
  layouts.forEach((b, gi) => {
    if (!opened.has(gi)) return;
    b.rows.forEach((row, ri) => {
      row.forEach((id, ni) => {
        const {x, y} = branchPos(b.at, ri, ni);
        out.push({
          id,
          x,
          y,
          d: DATA.get(id)!,
          active: gi === curBranch && ri === 0 && ni === 0,
          done: false,
          op: 1,
        });
      });
    });
  });

  return out;
};

type DrawnEdge = {id: string; x1: number; y1: number; x2: number; y2: number; on: boolean};

const drawnEdges = (stepIdx: number): DrawnEdge[] => {
  const focus = stepFocus[stepIdx];
  const cur = STEPS[stepIdx];
  const curBranch = cur.kind === 'branch' ? cur.gi : -1;

  const opened = new Set<number>();
  STEPS.slice(0, stepIdx + 1).forEach((s) => {
    if (s.kind === 'branch') opened.add(s.gi);
  });

  const out: DrawnEdge[] = [];
  const right = (i: number) => {
    const p = mainPos(i);
    return {x: p.x + NW, y: p.y + NH / 2};
  };
  const left = (i: number) => {
    const p = mainPos(i);
    return {x: p.x, y: p.y + NH / 2};
  };

  // 主链边
  for (let i = 0; i < mainIds.length - 1; i++) {
    const a = right(i);
    const b = left(i + 1);
    out.push({id: `e-m${i}`, x1: a.x, y1: a.y, x2: b.x, y2: b.y, on: i < focus});
  }

  // 分支边
  layouts.forEach((b, gi) => {
    if (!opened.has(gi)) return;
    const src = right(b.at);
    b.rows.forEach((row, ri) => {
      const first = branchPos(b.at, ri, 0);
      out.push({
        id: `e-b${gi}-${ri}`,
        x1: src.x,
        y1: src.y,
        x2: first.x,
        y2: first.y + NH / 2,
        on: gi === curBranch && ri === 0,
      });
      row.forEach((_, ni) => {
        if (ni >= row.length - 1) return;
        const p1 = branchPos(b.at, ri, ni);
        const p2 = branchPos(b.at, ri, ni + 1);
        out.push({
          id: `e-b${gi}-${ri}-${ni}`,
          x1: p1.x + NW,
          y1: p1.y + NH / 2,
          x2: p2.x,
          y2: p2.y + NH / 2,
          on: false,
        });
      });
    });
  });

  return out;
};

/** 三次贝塞尔：两端水平进出 */
const edgeD = (e: DrawnEdge): string => {
  const dx = (e.x2 - e.x1) / 2;
  return `M ${e.x1} ${e.y1} C ${e.x1 + dx} ${e.y1}, ${e.x2 - dx} ${e.y2}, ${e.x2} ${e.y2}`;
};

// ── 总装 ─────────────────────────────────────────────────────────────────

export const PreviewSop: React.FC = () => {
  const frame = useCurrentFrame();

  const headP = ease((frame - INTRO) / HEAD_MOVE);
  const lineP = (i: number) => ease((frame - i * 20) / 16);

  const flowT = frame - (INTRO + HEAD_MOVE);
  const stepIdx = Math.max(0, Math.min(STEPS.length - 1, Math.floor(flowT / BEAT)));
  const localD = flowT - stepIdx * BEAT;
  const cur = STEPS[stepIdx];

  const focus = stepFocus[stepIdx];
  // 让焦点节点落在画面偏左（左边留 300px 给上一格）
  const viewX = 300 - focus * STEP_X;
  const viewY = (1080 - (NH + ROW_H * 3)) / 2;

  const nodes = drawnNodes(stepIdx);
  const edges = drawnEdges(stepIdx);

  return (
    <AbsoluteFill style={{backgroundColor: COLOR.bg, color: COLOR.text, fontFamily: FONT.family}}>
      {/* 开场三行 */}
      <div
        style={{
          position: 'absolute',
          left: 0,
          right: 0,
          top: 250,
          textAlign: 'center',
          padding: '0 140px',
          opacity: 1 - headP,
        }}
      >
        {HEADLINE_LINES.map((line, i) => {
          const p = lineP(i);
          const next = lineP(i + 1);
          const dim = i === HEADLINE_LINES.length - 1 ? 0 : next;
          return (
            <div
              key={line}
              style={{
                fontSize: lerp(62, 40, dim),
                fontWeight: 700,
                lineHeight: 1.4,
                letterSpacing: 2,
                color: dim > 0.3 ? COLOR.textFaint : COLOR.text,
                opacity: p * (1 - dim * 0.55),
                transform: `translateY(${Math.round((1 - p) * 10)}px)`,
                marginTop: i === 0 ? 0 : lerp(10, 2, dim),
              }}
            >
              {line}
            </div>
          );
        })}
      </div>

      {/* 流程：一张世界坐标的画布，窗口在它上面平移 */}
      <div
        style={{
          position: 'absolute',
          inset: 0,
          opacity: fluxOpacity(flowT),
          overflow: 'hidden',
        }}
      >
        <div
          style={{
            position: 'absolute',
            left: 0,
            top: 0,
            width: W,
            height: H,
            transform: `translate(${Math.round(viewX)}px, ${Math.round(viewY)}px)`,
          }}
        >
          {/* 连线 */}
          <svg width={W} height={H} style={{position: 'absolute', left: 0, top: 0}}>
            <defs>
              <marker
                id="sop-arrow"
                viewBox="0 0 12 12"
                markerWidth="9"
                markerHeight="9"
                refX="10"
                refY="6"
                orient="auto"
                markerUnits="userSpaceOnUse"
              >
                <path d="M 1 1 L 11 6 L 1 11" fill="none" stroke={COLOR.borderStrong} strokeWidth="2" />
              </marker>
              <marker
                id="sop-arrow-on"
                viewBox="0 0 12 12"
                markerWidth="9"
                markerHeight="9"
                refX="10"
                refY="6"
                orient="auto"
                markerUnits="userSpaceOnUse"
              >
                <path d="M 1 1 L 11 6 L 1 11" fill="none" stroke={COLOR.accent} strokeWidth="2.4" />
              </marker>
            </defs>
            {edges.map((e) => (
              <path
                key={e.id}
                d={edgeD(e)}
                fill="none"
                stroke={e.on ? COLOR.accent : COLOR.textDim}
                strokeWidth={e.on ? 3 : 2.5}
                strokeDasharray={e.on ? undefined : '6 6'}
                opacity={e.on ? 1 : 0.85}
                markerEnd={`url(#${e.on ? 'sop-arrow-on' : 'sop-arrow'})`}
              />
            ))}
          </svg>

          {/* 节点 */}
          {nodes.map((n) => {
            const c = NODE_TYPE[n.d.type].color;
            const on = n.active;
            return (
              <div
                key={n.id}
                style={{
                  position: 'absolute',
                  left: n.x,
                  top: n.y,
                  width: NW,
                  minHeight: NH,
                  boxSizing: 'border-box',
                  padding: '12px 14px',
                  borderRadius: 12,
                  border: `1.5px solid ${on ? c : COLOR.border}`,
                  background: on ? hexA(c, 0.14) : COLOR.panel,
                  opacity: on ? 1 : n.done ? 0.85 : 0.6,
                }}
              >
                <div style={{display: 'flex', alignItems: 'center', gap: 7}}>
                  <span style={{width: 7, height: 7, borderRadius: 999, background: c, flexShrink: 0}} />
                  <span style={{fontSize: 17, color: c, flexShrink: 0}}>
                    {NODE_TYPE[n.d.type].label}
                  </span>
                  <span
                    style={{
                      fontSize: 21,
                      fontWeight: 600,
                      color: COLOR.text,
                      whiteSpace: 'nowrap',
                    }}
                  >
                    {n.d.title}
                  </span>
                </div>
                <div
                  style={{
                    fontFamily: FONT.mono,
                    fontSize: 17,
                    color: COLOR.textDim,
                    marginTop: 16,
                    lineHeight: 1.35,
                  }}
                >
                  {n.d.sub}
                </div>
              </div>
            );
          })}
        </div>
      </div>

      {/* 收尾 */}
      {cur.kind === 'branch' && stepIdx === STEPS.length - 1 ? (
        <div
          style={{
            position: 'absolute',
            left: 0,
            right: 0,
            bottom: 60,
            textAlign: 'center',
            fontSize: 22,
            color: COLOR.textFaint,
            opacity: ease(localD / 16),
          }}
        >
          每个用户节点后面都是一排可选的分支 —— 挑哪个，流就从哪儿接着跑
        </div>
      ) : null}
    </AbsoluteFill>
  );
};

/** 流程图入场：开场字卡走完之后淡进来 */
const fluxOpacity = (flowT: number) =>
  flowT > -24 ? ease((flowT + 24) / 26) : 0;
