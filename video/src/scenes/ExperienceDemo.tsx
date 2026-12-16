// 经验系统：它帮的不是 AI，是你。
//
//   ① 帮 AI 成长（划掉） / 帮你成长
//   ② 灵感 → 资产 → 目标 → 结论，四样东西成一个环
//   ③ 目标可以按依赖拆解，也可以按子目标拆解
//   ④ 倒着推，就知道现在该做什么
//
// 颜色全部取自 theme.ts。

import React from 'react';
import {AbsoluteFill, interpolate, useCurrentFrame} from 'remotion';
import {COLOR, EASE, FONT} from '../theme';
import {StorySfx} from '../components/StorySfx';
import {makeStory, type ActionDef} from '../timeline/timeline';

const CLAMP = {extrapolateLeft: 'clamp', extrapolateRight: 'clamp'} as const;
const ease = (t: number, a: number, b: number) =>
  interpolate(t, [a, b], [0, 1], {...CLAMP, easing: EASE.out});

const rgba = (hex: string, a: number) => {
  const n = parseInt(hex.slice(1), 16);
  return `rgba(${(n >> 16) & 255}, ${(n >> 8) & 255}, ${n & 255}, ${a})`;
};

type State = {step: number; since: number};
type Action = {type: 'go'; step: number};

const EMPTY: State = {step: 0, since: 0};
const reduce = (_s: State, a: Action, at = 0): State => ({step: a.step, since: at});

const S = {who: 0, loop: 1, tree: 2, back: 3} as const;

export const EXP_DEFS: Partial<Record<Action['type'], ActionDef<Action>>> = {
  go: {frames: 0, sfx: null},
};

export const EXP_STORY = makeStory<State, Action>(EMPTY, reduce, EXP_DEFS, [
  {id: 'who', frames: 220, type: 'go', step: S.who},
  {id: 'loop', frames: 330, type: 'go', step: S.loop},
  {id: 'tree', frames: 330, type: 'go', step: S.tree},
  {id: 'back', frames: 240, type: 'go', step: S.back},
]);

export const EXP_DEMO_FRAMES = EXP_STORY.frames;

// ---------------------------------------------------------------- ② 环形

const C = {cx: 960, cy: 520, r: 250};

const NODES = [
  {k: '灵感', d: '随手记下的想法', x: 960, y: 270},
  {k: '资产', d: '做出来能用的东西', x: 1210, y: 520},
  {k: '目标', d: '想去的地方', x: 960, y: 770},
  {k: '结论', d: '做完之后的一句话', x: 710, y: 520},
];

const ARROWS = [45, 135, 225, 315].map((deg) => {
  const rad = (deg * Math.PI) / 180;
  return {
    x: C.cx + C.r * Math.cos(rad),
    y: C.cy + C.r * Math.sin(rad),
    rot: (Math.atan2(Math.cos(rad), -Math.sin(rad)) * 180) / Math.PI,
  };
});

const LoopStage: React.FC<{l: number}> = ({l}) => {
  const inP = ease(l, 0, 26);
  const lit = l < 50 ? -1 : Math.min(4, Math.floor((l - 50) / 60));

  return (
    <>
      <svg width={1920} height={1080} style={{position: 'absolute', inset: 0}}>
        <circle
          cx={C.cx}
          cy={C.cy}
          r={C.r}
          fill="none"
          stroke={COLOR.border}
          strokeWidth={2}
          opacity={inP}
        />
        {ARROWS.map((a, i) => {
          const on = lit === i || (lit === 4 && i === 3);
          return (
            <g key={i} transform={`translate(${a.x}, ${a.y}) rotate(${a.rot})`}>
              <polygon
                points="-8,-9 11,0 -8,9"
                fill={on ? COLOR.accent : COLOR.border}
                opacity={inP}
              />
            </g>
          );
        })}
      </svg>

      <div
        style={{
          position: 'absolute',
          left: 0,
          right: 0,
          top: 480,
          textAlign: 'center',
          fontSize: 44,
          letterSpacing: 12,
          color: COLOR.textFaint,
          opacity: inP,
        }}
      >
        经验
      </div>

      {NODES.map((n, i) => {
        const on = lit === i || (lit === 4 && i === 0);
        const a = ease(l, 4 + i * 6, 24 + i * 6);
        return (
          <div
            key={n.k}
            style={{
              position: 'absolute',
              left: n.x - 130,
              top: n.y - 50,
              width: 260,
              height: 100,
              borderRadius: 14,
              border: `1px solid ${on ? COLOR.accent : COLOR.border}`,
              background: on ? rgba(COLOR.accent, 0.12) : COLOR.panel,
              display: 'flex',
              flexDirection: 'column',
              justifyContent: 'center',
              alignItems: 'center',
              gap: 8,
              opacity: a * (on ? 1 : 0.6),
            }}
          >
            <span style={{fontSize: 30, color: COLOR.text}}>{n.k}</span>
            <span style={{fontSize: 18, color: COLOR.textDim}}>{n.d}</span>
          </div>
        );
      })}
    </>
  );
};

// ---------------------------------------------------------------- ③ 目标拆解

const TREE = {
  root: {x: 470, y: 520, t: '人生终极目标'},
  mids: [
    {x: 940, y: 300, t: '做出自己的产品'},
    {x: 940, y: 520, t: '跑通第一笔收入'},
    {x: 940, y: 740, t: '能脱开现在的工作'},
  ],
  deps: [
    {x: 1420, y: 300, t: '先做出一个原型'},
    {x: 1420, y: 520, t: '先找到 10 个人愿意试'},
    {x: 1420, y: 740, t: '先有一笔稳定收入'},
  ],
};

const NW = 320;
const NH = 96;

const Box: React.FC<{x: number; y: number; t: string; on?: boolean; op: number}> = ({
  x,
  y,
  t,
  on = false,
  op,
}) => (
  <div
    style={{
      position: 'absolute',
      left: x - NW / 2,
      top: y - NH / 2,
      width: NW,
      height: NH,
      borderRadius: 14,
      border: `1px solid ${on ? COLOR.accent : COLOR.border}`,
      background: on ? rgba(COLOR.accent, 0.14) : COLOR.panel,
      display: 'flex',
      alignItems: 'center',
      justifyContent: 'center',
      fontSize: 24,
      color: COLOR.text,
      opacity: op,
    }}
  >
    {t}
  </div>
);

/** 子目标：实线，从左框右缘到右框左缘 */
const Solid: React.FC<{x1: number; y1: number; x2: number; y2: number; op: number}> = ({
  x1,
  y1,
  x2,
  y2,
  op,
}) => (
  <svg
    width={1920}
    height={1080}
    style={{position: 'absolute', inset: 0, pointerEvents: 'none'}}
  >
    <path
      d={`M ${x1} ${y1} C ${x1 + 90} ${y1}, ${x2 - 90} ${y2}, ${x2} ${y2}`}
      fill="none"
      stroke={COLOR.accent}
      strokeWidth={2}
      strokeDasharray={2000}
      strokeDashoffset={(1 - op) * 2000}
      opacity={op > 0 ? 0.7 : 0}
    />
  </svg>
);

/** 依赖：虚线，两个框之间的一串短横 */
const Dash: React.FC<{x1: number; y: number; x2: number; op: number}> = ({x1, y, x2, op}) => (
  <div
    style={{
      position: 'absolute',
      left: x1,
      top: y - 1,
      width: (x2 - x1) * op,
      height: 2,
      backgroundImage: `repeating-linear-gradient(90deg, ${COLOR.textFaint} 0 10px, transparent 10px 20px)`,
      opacity: op > 0 ? 1 : 0,
    }}
  />
);

/**
 * l 决定这棵树长到哪一步（节点和线的进场）。
 * back=true 时复用已经长好的那棵树（l 传入的是接续的帧），另给 bl 算倒推的节拍。
 */
const TreeStage: React.FC<{l: number; back?: boolean; bl?: number}> = ({
  l,
  back = false,
  bl = 0,
}) => {
  const rootIn = ease(l, 4, 26);
  const backStep = back ? Math.floor((bl - 30) / 40) : -1;

  return (
    <>
      {TREE.mids.map((m, i) => (
        <Solid
          key={`s${i}`}
          x1={TREE.root.x + NW / 2}
          y1={TREE.root.y}
          x2={m.x - NW / 2}
          y2={m.y}
          op={ease(l, 50 + i * 20, 90 + i * 20)}
        />
      ))}

      {TREE.mids.map((m, i) => (
        <Dash
          key={`d${i}`}
          x1={m.x + NW / 2 + 10}
          y={m.y}
          x2={TREE.deps[i].x - NW / 2 - 10}
          op={ease(l, 150 + i * 16, 190 + i * 16)}
        />
      ))}

      <Box
        x={TREE.root.x}
        y={TREE.root.y}
        t={TREE.root.t}
        op={rootIn}
        on={back && backStep >= 2}
      />

      {TREE.mids.map((m, i) => (
        <Box
          key={m.t}
          x={m.x}
          y={m.y}
          t={m.t}
          op={ease(l, 84 + i * 20, 110 + i * 20)}
          on={back ? backStep === 1 : l > 90 + i * 20}
        />
      ))}

      {TREE.deps.map((d, i) => (
        <Box
          key={d.t}
          x={d.x}
          y={d.y}
          t={d.t}
          op={ease(l, 164 + i * 16, 190 + i * 16)}
          on={back ? backStep >= 0 : l > 170 + i * 16}
        />
      ))}

      {/* 两处标注 */}
      <div
        style={{
          position: 'absolute',
          left: 500,
          top: 236,
          fontSize: 22,
          color: COLOR.textFaint,
          opacity: ease(l, 60, 90),
        }}
      >
        子目标拆解
      </div>
      <div
        style={{
          position: 'absolute',
          left: 1150,
          top: 236,
          fontSize: 22,
          color: COLOR.textFaint,
          opacity: ease(l, 160, 190),
        }}
      >
        依赖拆解
      </div>
    </>
  );
};

// ---------------------------------------------------------------- 组件

export const ExperienceDemo: React.FC = () => {
  const frame = useCurrentFrame();
  const fadeIn = interpolate(frame, [0, 15], [0, 1], CLAMP);

  const at = (id: string) => EXP_STORY.at(id);
  const now = EXP_STORY.now(frame);
  const cur = (now.step as {id?: string}).id;
  // 这一步的相对帧（0 = 这一步起点）
  const l = now.d;

  const aLeft = ease(l, 4, 26);
  const strike = ease(l, 30, 60);
  const aRight = ease(l, 70, 96);

  return (
    <AbsoluteFill style={{backgroundColor: COLOR.bg, opacity: fadeIn, overflow: 'hidden'}}>
      {cur === 'who' ? (
        <div
          style={{
            position: 'absolute',
            inset: 0,
            display: 'flex',
            alignItems: 'center',
            justifyContent: 'center',
            gap: 160,
          }}
        >
          <div style={{position: 'relative', opacity: aLeft}}>
            <div style={{fontSize: 68, color: COLOR.textDim}}>帮 AI 成长</div>
            <div
              style={{
                position: 'absolute',
                left: 0,
                top: '52%',
                height: 4,
                width: `${strike * 100}%`,
                background: COLOR.accentRed,
              }}
            />
          </div>

          <div style={{fontSize: 68, color: COLOR.text, opacity: aRight}}>
            <span style={{color: COLOR.accentGreen}}>✓ </span>
            帮你成长
          </div>
        </div>
      ) : null}

      {cur === 'loop' ? <LoopStage l={l} /> : null}
      {cur === 'tree' ? <TreeStage l={l} /> : null}
      {cur === 'back' ? (
        <div style={{position: 'absolute', inset: 0, opacity: ease(l, 0, 12)}}>
          {/* 复用已经长好的那棵树：把 tree 那步的时长接在后面 */}
          <TreeStage l={l + at('tree').dur} back bl={l} />
        </div>
      ) : null}

      {/* 字幕 */}
      <StorySfx story={EXP_STORY} defs={EXP_DEFS} />
    </AbsoluteFill>
  );
};
