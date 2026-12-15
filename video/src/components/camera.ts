// 镜头：在世界坐标里「看哪里、放大多少」，换算成一层 transform。
//
// 世界是一张大画布（窗口全摆在上面），镜头决定观众看到哪一块。
// 关键帧之间用 EASE.inOut 插值 —— 边移动边推拉，看起来像一次飞行。
//
// 注意换算顺序：CSS 的 transform 从右往左算，
// `scale(s) translate(-x, -y)` 得到的屏幕坐标是 (wx - x) * s，
// 所以要把世界点 (cx, cy) 摆到画面正中，x = cx - 宽 / (2s)。

import {interpolate} from 'remotion';
import {EASE} from '../theme';

export type Shot = {
  at: number;
  /** 对准世界里的哪个点，它落在画面正中 */
  cx: number;
  cy: number;
  /** 放大多少，1 = 世界像素等于屏幕像素 */
  s: number;
};

export type Cam = {x: number; y: number; s: number};

const CLAMP = {extrapolateLeft: 'clamp', extrapolateRight: 'clamp'} as const;

export const makeCamera = (shots: Shot[], w: number, h: number) => {
  return (t: number): Cam => {
    let i = 0;
    for (let k = 0; k < shots.length; k++) if (shots[k].at <= t) i = k;

    const a = shots[i];
    const b = shots[Math.min(i + 1, shots.length - 1)];

    const p =
      b.at <= a.at
        ? 1
        : interpolate(t, [a.at, b.at], [0, 1], {...CLAMP, easing: EASE.inOut});

    const cx = a.cx + (b.cx - a.cx) * p;
    const cy = a.cy + (b.cy - a.cy) * p;
    const s = a.s + (b.s - a.s) * p;

    return {x: cx - w / (2 * s), y: cy - h / (2 * s), s};
  };
};
