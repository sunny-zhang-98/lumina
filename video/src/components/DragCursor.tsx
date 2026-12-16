// 拖动光标：按住起点，拖到终点，松开。
//
// 和 ClickCursor 一样，坐标每帧从 DOM 现取；步内的分段查 ../timeline/click.ts
// 的拖动段表（move → hover → press → hold → release）。
//
// 拖动之外的部分都交给 ClickCursor —— 这里只负责「拖动」那一步，
// 两步同时画在画布上（点击光标不画拖动步，拖动光标不管别的步）。

import React from 'react';
import {interpolate, useCurrentFrame} from 'remotion';
import {COLOR, EASE} from '../theme';
// EASE 只用于「移动到起点」那段的缓动；拖动这截的曲线自己给（见 p 的算法）
import {dragSpans} from '../timeline/click';
import {targetCenter} from './ClickCursor';
import type {Story} from '../timeline/timeline';

const gate = (f: number, a: number, b: number, ease = EASE.out) =>
  interpolate(f, [a, b], [0, 1], {
    extrapolateLeft: 'clamp',
    extrapolateRight: 'clamp',
    easing: ease,
  });

type DragStep = {
  from: number;
  duration: number;
  /** 起点元素的 data-click 值 */
  start: string;
  /** 终点元素的 data-click 值 */
  end: string;
};

/** 从 story 里挑出 drag 步骤 */
const stepsOf = (story: Story<unknown, unknown>): DragStep[] => {
  const out: DragStep[] = [];
  story.steps.forEach((s, i) => {
    const any = s as {type?: string; from?: string; to?: string};
    if (any.type !== 'drag' || !any.from || !any.to) return;
    out.push({
      from: story.starts[i],
      duration: story.durs[i],
      start: any.from,
      end: any.to,
    });
  });
  return out;
};

export type DragCursorState = {
  x: number;
  y: number;
  opacity: number;
  /** 0..1，按住的力度（拖动段全程 1） */
  press: number;
  /** 当前在拖哪一步（-1 = 不在拖） */
  stepIndex: number;
};

const HIDDEN: DragCursorState = {x: 0, y: 0, opacity: 0, press: 0, stepIndex: -1};

/** 这一帧拖到哪了。不在拖动步里就返回隐藏 */
export const useDragCursor = (story: Story<unknown, unknown>): DragCursorState => {
  const frame = useCurrentFrame();
  const steps = stepsOf(story);

  let idx = -1;
  for (let i = 0; i < steps.length; i++) {
    if (frame >= steps[i].from && frame < steps[i].from + steps[i].duration) idx = i;
  }
  if (idx < 0) return HIDDEN;

  const step = steps[idx];
  const a = targetCenter(step.start);
  const b = targetCenter(step.end);
  if (!a || !b) return HIDDEN;

  const ds = dragSpans();
  const d = frame - step.from;
  const press = ds.at('press');
  const hold = ds.at('hold');
  const release = ds.at('release');

  // 按下那一瞬间就开始走，不留「按住不动」的停顿。
  // ease 也不是 inOut —— 人手是「一下就走」：先快，中段保持，末段收住
  // 按下和拖动同时：段表里 move/hover/press 加起来是「走到起点」的预备，
  // 拖动不该等它们。按下那一刻起就直接全速走，末段收住
  // 从第 0 帧就走，但「走完」定在 press 段末尾 —— 后面 hold 那段是停住不动的余量，
  // 不该把速度摊薄（摊薄了就慢得不像手拖的）
  const t0 = 0;
  const span = Math.max(1, press.to - t0);
  const raw = Math.max(0, Math.min(1, (d - t0) / span));
  const p = raw < 0.85 ? (raw / 0.85) * 0.93 : 0.93 + ((raw - 0.85) / 0.15) * 0.07;
  const drag = {
    x: a.x + (b.x - a.x) * p,
    y: a.y + (b.y - a.y) * p,
  };

  // 抬手：停在终点。press 直接归 0 —— 0<x<1 那段是点击涟漪，拖动不要
  if (d >= release.from) {
    return {...b, opacity: 0.95, press: 0, stepIndex: idx};
  }

  // 按下（press）之后才算「按住了」；之前是手指放到按钮上，力度 0
  const pressed = d >= press.from;
  return {...drag, opacity: 0.95, press: pressed ? (d < hold.from ? 0.35 : 1) : 0, stepIndex: idx};
};

/** 拖动光标：只在拖动步内出现 */
export const DragCursor: React.FC<{story: Story<unknown, unknown>}> = ({story}) => {
  const {x, y, opacity, press, stepIndex} = useDragCursor(story);
  if (stepIndex < 0) return null;

  const px = (v: number) => `${Math.round(v)}px`;

  return (
    <div style={{position: 'absolute', inset: 0, pointerEvents: 'none'}}>
      {press > 0 && press < 1 ? (
        <div
          style={{
            position: 'absolute',
            left: px(x - 24),
            top: px(y - 24),
            width: 48,
            height: 48,
            borderRadius: '50%',
            border: `2px solid ${COLOR.accentWarm}`,
            opacity: (1 - press) * 0.85,
            transform: `scale(${(0.4 + press * 0.9).toFixed(3)})`,
            pointerEvents: 'none',
          }}
        />
      ) : null}
      <svg
        width={30}
        height={30}
        viewBox="0 0 24 24"
        style={{
          position: 'absolute',
          left: px(x),
          top: px(y),
          opacity,
          transform: `scale(${(1 - press * 0.12).toFixed(3)})`,
          transformOrigin: '0 0',
          filter: `drop-shadow(0 2px 5px ${COLOR.shadowStrong})`,
          pointerEvents: 'none',
        }}
      >
        <path
          d="M4 2 L4 19.4 L8.7 14.9 L11.7 21.4 L14.8 20 L11.7 13.4 L17.9 13.4 Z"
          fill={COLOR.text}
          stroke={COLOR.bgSoft}
          strokeWidth={1.15}
          strokeLinejoin="round"
        />
      </svg>
    </div>
  );
};
