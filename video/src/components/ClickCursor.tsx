import React, {useLayoutEffect} from 'react';
import {interpolate, useCurrentFrame} from 'remotion';
import {COLOR, EASE} from '../theme';
import {clickSpans} from '../timeline/click';
import type {Story} from '../timeline/timeline';

// 步内分段（移动/悬停/按下/按住/抬起）全部来自 ../timeline/click.ts，
// 全片一个节奏；这里不再留任何数字。

// 鼠标点击动画：移动 → 悬停 → 按下 → 涟漪。
//
// 用法：把要点的按钮给一个 data-click 属性，值唯一。
//   <button data-click="u2-exclude">排除</button>
//
// 点击位置在**动画开始时**从 DOM 现取，不依赖任何外部传入的坐标。
//
// 浅色主题下光标改成深填充 + 浅描边（原来是浅填充 + 深描边）。

// ---------------------------------------------------------------- 类型

/** 一段鼠标动作（由 story 里的 click 步骤换算出来，组件内部用） */
type ClickStep = {
  /** 段起始帧 */
  from: number;
  /** 段长（帧） */
  duration: number;
  /** 目标按钮的 data-click 值 */
  target: string;
  /** 指到它时给这个元素挂的类名 */
  hoverClass?: string;
  /** 按下它时挂的类名 */
  pressClass?: string;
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
  /** 悬停 / 按下时要挂的类名（来自这一步的 click 步骤） */
  hoverClass?: string;
  pressClass?: string;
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

// 每步内部的时间分配不在组件里写死 —— 一律查 click.ts 的段表。

/** 光标起点在画布外：前半段不该看见鼠标 */
const REST = {x: 1920 + 260, y: 1080 + 160};

/** 从 story 里挑出 click 步骤，换算成光标脚本 */
const stepsOf = (story: Story<unknown, unknown>): ClickStep[] => {
  const out: ClickStep[] = [];
  story.steps.forEach((s, i) => {
    const any = s as {
      type?: string;
      target?: string;
      hoverClass?: string;
      pressClass?: string;
    };
    if (any.type !== 'click' || !any.target) return;
    out.push({
      from: story.starts[i],
      duration: story.durs[i],
      target: any.target,
      hoverClass: any.hoverClass,
      pressClass: any.pressClass,
    });
  });
  return out;
};

/** 这一帧鼠标在哪、有没有按下 */
const computeCursor = (
  steps: ClickStep[],
  rest: {x: number; y: number},
  frame: number,
): CursorState => {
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
  const cs = clickSpans(); // move / hover / press 三段，全片一个节奏

  // 移动阶段
  if (d < cs.at('move').to) {
    const p = gate(d, cs.at('move').from, cs.at('move').to, EASE.inOut);
    return {...bezier(prevPos, target, p), opacity: 0.95, press: 0, stepIndex: idx};
  }

  // 到达后：先停在按钮上 hover 一会儿，再按下
  const press = cs.at('press');
  const held = press.from;
  const pressing = d >= held && d < press.to;
  const pressP = gate(d, press.from, press.to, EASE.inOut);

  // 停在按钮中心，按下
  return {
    x: target.x,
    y: target.y,
    opacity: 0.95,
    press: pressing ? Math.sin(pressP * Math.PI) : 0,
    hoverTarget: d >= cs.at('move').to ? step.target : undefined,
    pressedTarget: pressing ? step.target : undefined,
    stepIndex: idx,
  };
};

/**
 * 光标状态：这一帧鼠标在哪、有没有按下、该给哪个元素挂哪个类名。
 * 只要给 story，中间怎么算外面不用管。
 */
export const useClickCursor = (story: Story<unknown, unknown>): CursorState => {
  const frame = useCurrentFrame();
  const steps = stepsOf(story);
  const st = computeCursor(steps, REST, frame);
  const step = steps[st.stepIndex];
  if (!step) return st;
  return {
    ...st,
    // 类名只在这一步真正指到 / 按到它的时候才有意义
    hoverClass: st.hoverTarget ? step.hoverClass : undefined,
    pressClass: st.pressedTarget ? step.pressClass : undefined,
  };
};

/**
 * 高亮：给被指到 / 按到的那个元素挂类名，离开就摘掉。
 * 只认 data-click 精确匹配 —— 全片同时只会有一个按钮亮着。
 * 类名由 click 步骤自己带（hoverClass / pressClass），这里不认识元素类型。
 */
const useHighlight = (
  hoverTarget: string | undefined,
  hoverClass: string | undefined,
  pressedTarget: string | undefined,
  pressedClass: string | undefined,
) => {
  useLayoutEffect(() => {
    const mark = (target?: string, cls?: string) => {
      if (!target || !cls) return undefined;
      const el = document.querySelector(`[data-click="${target}"]`);
      if (!el) return undefined;
      el.classList.add(cls);
      return () => el.classList.remove(cls);
    };
    const undo = [mark(hoverTarget, hoverClass), mark(pressedTarget, pressedClass)];
    return () => undo.forEach((f) => f?.());
  }, [hoverTarget, hoverClass, pressedTarget, pressedClass]);
};

// ---------------------------------------------------------------- 指针图形

export const ClickCursor: React.FC<{story: Story<any, any>}> = ({story}) => {
  const state = useClickCursor(story);
  const {x, y, opacity, press, hoverTarget, pressedTarget, hoverClass, pressClass} = state;
  const px = (v: number) => `${Math.round(v)}px`;

  // 高亮：把类名挂到「被指到 / 按到」的那一个元素上（靠 data-click 精确匹配）
  useHighlight(hoverTarget, hoverClass, pressedTarget, pressClass);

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
