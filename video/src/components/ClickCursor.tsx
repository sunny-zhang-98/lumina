import React from 'react';
import {interpolate, useCurrentFrame} from 'remotion';
import {COLOR, EASE} from '../theme';

// 鼠标点击动画：移动 → 悬停 → 按下 → 涟漪。
//
// 用法：把要点的按钮给一个 data-click 属性，值唯一。
//   <button data-click="u2-exclude">排除</button>
//
// 点击位置在**动画开始时**从 DOM 现取，不依赖任何外部传入的坐标。
//
// 浅色主题下光标改成深填充 + 浅描边（原来是浅填充 + 深描边）。

// ---------------------------------------------------------------- 类型

export type ClickStep = {
  /** 段起始帧 */
  from: number;
  /** 段长（帧） */
  duration: number;
  /** 目标按钮的 data-click 值 */
  target: string;
  /** 本步点击生效的帧偏移（相对 from），默认 40 */
  pressAt?: number;
  /** 拖动终点：给了就演「按下 target → 拖到 dragTo → 抬起」 */
  dragTo?: string;
};

export type CursorState = {
  x: number;
  y: number;
  opacity: number;
  /** 0..1，按下再抬起的进度 */
  press: number;
  /** 当前悬停 / 按下的目标 */
  hoverTarget?: string;
  pressedTarget?: string;
  /** 当前处于第几步（-1 = 还没开始） */
  stepIndex: number;
};

// ---------------------------------------------------------------- 取坐标

/** 画布根的 id，场景里的 AbsoluteFill 要挂上它 */
export const CANVAS_ID = 'cc-canvas';

const canvasRoot = (): HTMLElement | null =>
  typeof document === 'undefined' ? null : document.getElementById(CANVAS_ID);

/**
 * 取按钮中心，换算回**画布逻辑坐标**。
 *
 * Remotion（Studio / 渲染器）会把 1920×1080 的画布缩放+居中放进视口，
 * getBoundingClientRect() 给的是缩放后的设备像素，直接拿来当 left/top 会差半屏。
 * 所以要用画布根的 rect 反算出 scale 和平移量。
 */
export const targetCenter = (selector: string): {x: number; y: number} | null => {
  if (typeof document === 'undefined') return null;
  const el = document.querySelector(`[data-click="${selector}"]`);
  if (!el) return null;
  const r = el.getBoundingClientRect();
  if (r.width === 0 && r.height === 0) return null;

  const cx = r.x + r.width / 2;
  const cy = r.y + r.height / 2;

  const root = canvasRoot();
  if (!root) return {x: cx, y: cy};

  const rr = root.getBoundingClientRect();
  // offsetWidth 是布局尺寸，不受 transform 影响
  const logicalW = root.offsetWidth || rr.width;
  const scale = logicalW > 0 ? rr.width / logicalW : 1;
  if (!scale) return {x: cx, y: cy};

  return {x: (cx - rr.x) / scale, y: (cy - rr.y) / scale};
};

/**
 * 取元素在画布逻辑坐标里的上下边。
 *
 * 拖动判断「鼠标有没有进入这一行」必须看边，不能看中心 ——
 * 看中心的话，得等光标越过中线才算选中，手感差半行。
 */
export const targetBox = (
  selector: string,
): {top: number; bottom: number} | null => {
  if (typeof document === 'undefined') return null;
  const el = document.querySelector(`[data-click="${selector}"]`);
  if (!el) return null;
  const r = el.getBoundingClientRect();
  if (r.width === 0 && r.height === 0) return null;

  const root = canvasRoot();
  if (!root) return {top: r.top, bottom: r.bottom};

  const rr = root.getBoundingClientRect();
  const logicalW = root.offsetWidth || rr.width;
  const scale = logicalW > 0 ? rr.width / logicalW : 1;
  if (!scale) return {top: r.top, bottom: r.bottom};

  return {top: (r.top - rr.y) / scale, bottom: (r.bottom - rr.y) / scale};
};

// ---------------------------------------------------------------- 缓动

const gate = (f: number, a: number, b: number, ease = EASE.out) =>
  interpolate(f, [a, b], [0, 1], {
    extrapolateLeft: 'clamp',
    extrapolateRight: 'clamp',
    easing: ease,
  });

/** 二次贝塞尔：手先抬起来再落下 */
const bezier = (a: {x: number; y: number}, b: {x: number; y: number}, p: number) => {
  const mx = (a.x + b.x) / 2;
  const my = Math.min(a.y, b.y) - 56;
  const q = 1 - p;
  return {
    x: q * q * a.x + 2 * q * p * mx + p * p * b.x,
    y: q * q * a.y + 2 * q * p * my + p * p * b.y,
  };
};

// ---------------------------------------------------------------- 主 hook

/** 每步内部的时间分配 */
const MOVE_B = 42; // 移动结束
const PRESS_A = 44; // 开始按下
const PRESS_B = 54; // 按下结束（生效点）

export const useClickCursor = (
  steps: ClickStep[],
  rest: {x: number; y: number},
): CursorState => {
  const frame = useCurrentFrame();

  // 计算到第几步
  let idx = -1;
  for (let i = 0; i < steps.length; i++) {
    if (frame >= steps[i].from) idx = i;
    else break;
  }

  if (idx < 0) {
    return {
      ...rest,
      opacity: gate(frame, 20, 38) * 0.95,
      press: 0,
      stepIndex: -1,
    };
  }

  // 起点：上一段的落点；第一段用 rest
  const step = steps[idx];
  const prevPos =
    idx === 0 ? rest : targetCenter(steps[idx - 1].target) ?? rest;
  const target = targetCenter(step.target);

  if (!target) {
    // 取不到目标位置就停在原处，不瞎飞
    return {...prevPos, opacity: 0.95, press: 0, stepIndex: idx};
  }

  const d = frame - step.from;
  const pressAt = step.pressAt ?? PRESS_A;

  // ── 拖动：移到起点 → 按住 → 拖到终点 → 抬起
  if (step.dragTo) {
    const dest = targetCenter(step.dragTo) ?? target;
    const pressStart = 40;
    const releaseAt = step.duration - 18;

    // 移到起点
    if (d < pressStart) {
      const p = gate(d, 0, pressStart, EASE.inOut);
      return {...bezier(prevPos, target, p), opacity: 0.95, press: 0, stepIndex: idx};
    }

    // 按住，从起点拖到终点
    if (d < releaseAt) {
      const p = gate(d, pressStart, releaseAt, EASE.inOut);
      return {
        x: target.x + (dest.x - target.x) * p,
        y: target.y + (dest.y - target.y) * p,
        opacity: 0.95,
        press: 1,
        stepIndex: idx,
      };
    }

    // 抬起
    const p = gate(d, releaseAt, releaseAt + 12, EASE.inOut);
    return {...dest, opacity: 0.95, press: 1 - p, stepIndex: idx};
  }

  // 移动阶段
  if (d < MOVE_B) {
    const p = gate(d, 0, MOVE_B, EASE.inOut);
    return {...bezier(prevPos, target, p), opacity: 0.95, press: 0, stepIndex: idx};
  }

  // 到达后：悬停 + 按下
  const pressing = d >= pressAt && d < pressAt + 10;
  const pressP = gate(d, pressAt, pressAt + 10, EASE.inOut);

  // 段末轻移，给下一段留出起点
  const settle = gate(d, step.duration - 26, step.duration - 6, EASE.inOut);
  const pos = {x: target.x + settle * 30, y: target.y + settle * 24};

  return {
    ...pos,
    opacity: 0.95,
    press: pressing ? Math.sin(pressP * Math.PI) : 0,
    hoverTarget: d >= MOVE_B && d < step.duration - 30 ? step.target : undefined,
    pressedTarget: pressing ? step.target : undefined,
    stepIndex: idx,
  };
};

/** 某一步是否已点击生效（过了 pressAt + 10） */
export const isClicked = (steps: ClickStep[], frame: number, index: number): boolean => {
  const s = steps[index];
  if (!s) return false;
  const pressAt = s.pressAt ?? PRESS_A;
  return frame - s.from >= pressAt + 10;
};

// ---------------------------------------------------------------- 指针图形

export const ClickCursor: React.FC<{state: CursorState}> = ({state}) => {
  const {x, y, opacity, press} = state;
  const px = (v: number) => `${Math.round(v)}px`;

  return (
    <div
      style={{
        position: 'absolute',
        inset: 0,
        pointerEvents: 'none',
      }}
    >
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
