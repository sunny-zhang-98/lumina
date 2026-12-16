// 上下文用量条 —— 消息区右上角那一个常驻的小卡片。
//
// 它只干一件事：把「现在上下文里还剩多少 token」这个数字摆在画面上，
// 并且**数字一变就让它自己跳**。
//
// 为什么单独一个组件而不是塞进 ContextCompare：
//   1. 数字是「秒级」的时间函数（work 没跑完时一直在涨），
//      而 ContextCompare 那一层只认 state（跑完才变），混在一起会打架
//   2. 它是浮层，不该进消息列那个缩放层，字号要单独控
//
// 数据从哪来：`contextUsage(state, time)` —— 全片唯一口径（contextActions.ts）。
// 这里只负责画，不自己算。

import React from 'react';
import {interpolate} from 'remotion';
import {COLOR, EASE, FONT} from '../theme';
import {contextUsage} from './contextActions';
import type {ContextState} from './contextActions';

/** 数字变化的强弱提示：从「变」到「稳」用多久（帧） */
const PULSE_FRAMES = 12;
/** 差值保留多久：这段时间里数字继续显示「-12.3k」 */
const DELTA_FRAMES = 46;

/**
 * 一段「变化时刻」：从这一帧起数字变到 value。
 * 场景把 story 里会改数的那几步拿出来喂给 usageTrack，这里就按帧查。
 */
export type UsageEvent = {at: number; total: number};

/** 取 time 处最近的一条事件（以及它前一条，用来算差值） */
export const usageAt = (
  events: UsageEvent[],
  time: number,
): {total: number; prev?: number; changedAt?: number} => {
  let i = -1;
  for (let k = 0; k < events.length; k++) {
    if (events[k].at <= time) i = k;
    else break;
  }
  if (i < 0) return {total: 0};
  const e = events[i];
  return {total: e.total, prev: i > 0 ? events[i - 1].total : undefined, changedAt: e.at};
};

/** 按帧查用量时拿到的东西 */
export type Usage = {total: number; prev?: number; changedAt?: number};

/**
 * 把「帧 → 用量」做成一条可以按帧查的函数。
 *
 * 从 story 的 state 派生 —— 和故事同源，不可能对不上。
 * 逐帧扫整条时间轴，凡是数字动过的帧都记一条（work 阶段每帧都在涨，
 * 所以不能只按 action 生效帧记）。
 */
export const makeUsage = (
  stateAt: (time: number) => ContextState,
  frames: number,
): {at: (time: number) => Usage} => {
  const events: UsageEvent[] = [];
  let prev = Number.NaN;
  for (let f = 0; f <= frames; f++) {
    const {total} = contextUsage(stateAt(f), f);
    if (Number.isNaN(prev)) prev = total;
    if (Math.abs(total - prev) >= 1) {
      events.push({at: f, total});
      prev = total;
    }
  }
  return {at: (time: number) => usageAt(events, time)};
};

export type ContextUsageProps = {
  /** 当前用量（token） */
  total: number;
  /** 上一次变化时的用量：用来算差值和脉冲 */
  prevTotal?: number;
  /** 从哪一帧开始变的（变化发生的帧） */
  changedAt?: number;
  /** 当前帧 */
  time: number;
  /** 累计省下来的 token（可选，显示成「已省 -xx」） */
  saved?: number;
  /** 显隐（0 = 不显示） */
  opacity?: number;
};

export const ContextUsage: React.FC<ContextUsageProps> = ({
  total,
  prevTotal,
  changedAt,
  time,
  saved = 0,
  opacity = 1,
}) => {
  const delta = prevTotal === undefined ? 0 : total - prevTotal;
  const hasDelta = Math.abs(delta) >= 1;

  // 变化后的一小段：脉冲从 1 衰到 0
  const pulse =
    changedAt === undefined || !hasDelta
      ? 0
      : interpolate(time, [changedAt, changedAt + PULSE_FRAMES], [1, 0], {
          extrapolateLeft: 'clamp',
          extrapolateRight: 'clamp',
          easing: EASE.out,
        });

  // 差值显示时长
  const deltaOp =
    changedAt === undefined || !hasDelta
      ? 0
      : interpolate(
          time,
          [changedAt, changedAt + 6, changedAt + DELTA_FRAMES, changedAt + DELTA_FRAMES + 12],
          [0, 1, 1, 0],
          {extrapolateLeft: 'clamp', extrapolateRight: 'clamp'},
        );

  const k = (total / 1000).toFixed(1);
  const arrow = delta > 0 ? '▲' : '▼';
  const deltaK = (Math.abs(delta) / 1000).toFixed(1);

  // 变化时整块描边亮一下（只用颜色，不缩放 —— 中文缩放着会发虚）
  const tone = delta > 0 ? COLOR.accentRed : COLOR.accentGreen;
  const ring = pulse > 0.02 ? `rgba(${hex2rgb(tone)}, ${0.25 + 0.55 * pulse})` : COLOR.border;

  return (
    <div
      style={{
        position: 'absolute',
        // 左上角
        top: 18,
        left: 18,
        opacity,
        pointerEvents: 'none',
        fontFamily: FONT.family,
      }}
    >
      <div
        style={{
          display: 'flex',
          flexWrap: 'wrap',
          alignItems: 'baseline',
          gap: 15,
          padding: '21px 30px',
          borderRadius: 24,
          // 半透明：底下的消息能透出来一点，别把内容压死
          background: `${COLOR.panel}CC`,
          border: `1.5px solid ${COLOR.border}`,
          backdropFilter: 'blur(6px)',
          boxShadow:
            pulse > 0.02
              ? `0 0 0 ${(3 + 6 * pulse).toFixed(2)}px ${ring}, 0 15px 42px ${COLOR.shadow}`
              : `0 15px 42px ${COLOR.shadow}`,
        }}
      >
        <span
          style={{
            fontSize: 23,
            letterSpacing: 1.5,
            color: COLOR.textFaint,
            fontFamily: FONT.mono,
          }}
        >
          上下文
        </span>
        <span
          style={{
            fontFamily: FONT.mono,
            fontSize: 60,
            fontWeight: 700,
            letterSpacing: 1.5,
            color: pulse > 0.02 ? tone : COLOR.text,
          }}
        >
          {k}k
        </span>
        <span style={{fontSize: 23, color: COLOR.textFaint, fontFamily: FONT.mono}}>
          tokens
        </span>

        {/* 差值：只在刚变过的那几十帧出现。和主数字同卡，不会掉到外面压住消息 */}
        <span
          style={{
            display: 'flex',
            alignItems: 'center',
            gap: 12,
            opacity: deltaOp,
            fontFamily: FONT.mono,
            fontSize: 33,
            fontWeight: 700,
            color: tone,
          }}
        >
          <span>
            {arrow} {deltaK}k
          </span>
          {saved > 0 ? (
            <span style={{color: COLOR.textFaint, fontWeight: 400, fontSize: 24}}>
              已省 {(saved / 1000).toFixed(1)}k
            </span>
          ) : null}
        </span>
      </div>
    </div>
  );
};

/** #RRGGBB → "r, g, b"，给 rgba() 拼透明度用 */
export const hex2rgb = (hex: string): string => {
  const n = parseInt(hex.slice(1), 16);
  return `${(n >> 16) & 255}, ${(n >> 8) & 255}, ${n & 255}`;
};
