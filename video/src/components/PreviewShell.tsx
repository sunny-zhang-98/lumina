// 「快速预览」五个场景共用的版式：左边标题 + 说明，右边一张简图。
//
// 每个场景 150 帧（5 秒），一屏只讲一件事。
// 规矩：颜色只从 theme.ts 出；动画只有 opacity + 整像素 translateY。

import React from 'react';
import {AbsoluteFill, interpolate} from 'remotion';
import {COLOR, EASE, FONT} from '../theme';

const CLAMP = {extrapolateLeft: 'clamp', extrapolateRight: 'clamp'} as const;
export const clamp01 = (v: number) => Math.max(0, Math.min(1, v));
export const ease = (v: number) =>
  interpolate(clamp01(v), [0, 1], [0, 1], {...CLAMP, easing: EASE.out});
export const rise = (a: number, d = 10) => `translateY(${Math.round((1 - a) * d)}px)`;

export const hexA = (hex: string, a: number) => {
  const n = parseInt(hex.slice(1), 16);
  return `rgba(${(n >> 16) & 255}, ${(n >> 8) & 255}, ${n & 255}, ${a})`;
};

export const PreviewShell: React.FC<{
  title: string;
  sub?: string;
  /** 文字入场进度 0..1 */
  p: number;
  /** 铺满的简图 */
  children: React.ReactNode;
}> = ({title, sub, p, children}) => (
  <AbsoluteFill style={{backgroundColor: COLOR.bg, color: COLOR.text, fontFamily: FONT.family}}>
    {/* 上面一行字：很轻，看完就忘，重心在动画 */}
    <div
      style={{
        position: 'absolute',
        left: 0,
        right: 0,
        top: 76,
        display: 'flex',
        alignItems: 'baseline',
        justifyContent: 'center',
        gap: 20,
        opacity: p,
        transform: rise(p, 10),
      }}
    >
      <span style={{fontSize: 40, fontWeight: 700, letterSpacing: 2}}>{title}</span>
      {sub ? <span style={{fontSize: 22, color: COLOR.textDim}}>{sub}</span> : null}
    </div>

    {/* 简图区：铺满余下空间 */}
    <div
      style={{
        position: 'absolute',
        left: 0,
        top: 170,
        width: '100%',
        bottom: 0,
        display: 'flex',
        alignItems: 'center',
        justifyContent: 'center',
        overflow: 'hidden',
      }}
    >
      {children}
    </div>
  </AbsoluteFill>
);
