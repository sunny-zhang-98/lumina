// 模式条：一个模式 = 一个工具集，同一时刻只有一个在跑。
//
// 对应 DESIGN.md：
//   「我们定义了一个模式作为一个工具集」
//   「每次只能激活一个模式，用户可以随时切换模式」
//   「这不会导致上下文缓存失效」
//
// 组件只认 (state, time)：激活态的强弱、缓存戳的渐入全按时差推算。
// 切换是瞬时的，但状态属性是渐变的 —— 靠 activeAt / idleAt 记时刻。
//
// 颜色全部取自 theme.ts；激活态的底色用主题色混一点白，浅底上才不会插出灰泥。

import React from 'react';
import {interpolate, interpolateColors} from 'remotion';
import {COLOR, EASE, FONT} from '../theme';

/** 模式 = 一个工具集 */
export type Mode = {
  id: string;
  name: string;
  /** 这个模式带的工具，卡上直接列出来 */
  tools: string[];
  /** 一句话说明 */
  note?: string;
  bornFrame: number;
  /** 变成激活态的时刻 */
  activeAt?: number;
  /** 被切走的时刻 */
  idleAt?: number;
  /** 被切走的时刻，同时标出「缓存仍然有效」 */
  cacheAt?: number;
};

export type ModeState = {
  modes: Mode[];
  /** 当前跑着的模式 */
  active?: string;
  /** 最近一次切换的时刻，场景配字幕用 */
  switchedAt?: number;
};

const FADE = 18;
const ACCENT = COLOR.accentPurple;
/** 激活态卡片底：主题色混 7% 到纸面里 */
const ACTIVE_BG = `color-mix(in srgb, ${ACCENT} 7%, ${COLOR.panel})`;
const TAG_BG = COLOR.chipBg;
const TAG_BORDER = COLOR.border;

/** 卡片最小高度，几行工具都撑得住 */
export const MODE_CARD_MIN_H = 236;

const clamp01 = (v: number) => Math.min(1, Math.max(0, v));
const ease = (v: number) =>
  interpolate(clamp01(v), [0, 1], [0, 1], {easing: EASE.out});

const rgba = (hex: string, a: number) => {
  const n = parseInt(hex.slice(1), 16);
  return `rgba(${(n >> 16) & 255}, ${(n >> 8) & 255}, ${n & 255}, ${a})`;
};

export const ModeBar: React.FC<{
  state: ModeState;
  /** 当前帧：和 state 里的 bornFrame / activeAt / cacheAt 是同一套坐标 */
  time: number;
  gap?: number;
}> = ({state, time, gap = 24}) => (
  <div style={{display: 'flex', alignItems: 'stretch', gap, width: '100%'}}>
    {state.modes.map((m) => {
      const inP = ease((time - m.bornFrame) / 16);

      // 激活强度：切进来的涨到 1，切走的落回 0，没激活过的一直是 0
      const on = state.active === m.id;
      const onP = on
        ? ease((time - (m.activeAt ?? m.bornFrame)) / FADE)
        : m.idleAt === undefined
          ? 0
          : 1 - ease((time - m.idleAt) / FADE);

      const cacheP = m.cacheAt === undefined ? 0 : ease((time - m.cacheAt) / FADE);

      const badge = on
        ? {text: '运行中', color: ACCENT, opacity: onP}
        : cacheP > 0
          ? {text: '缓存有效', color: COLOR.accentGreen, opacity: cacheP}
          : {text: '待命', color: COLOR.textFaint, opacity: 0.55};

      return (
        <div
          key={m.id}
          style={{
            flex: 1,
            minWidth: 0,
            minHeight: MODE_CARD_MIN_H,
            boxSizing: 'border-box',
            padding: '22px 24px',
            borderRadius: 16,
            display: 'flex',
            flexDirection: 'column',
            background: interpolateColors(onP, [0, 1], [COLOR.panel, ACTIVE_BG]),
            border: `1.5px solid ${interpolateColors(onP, [0, 1], [COLOR.border, ACCENT])}`,
            boxShadow: onP > 0.01 ? `0 0 ${Math.round(30 * onP)}px ${rgba(ACCENT, onP * 0.3)}` : 'none',
            opacity: inP * (0.5 + onP * 0.5),
            transform: `translateY(${Math.round((1 - inP) * 12)}px)`,
          }}
        >
          <div
            style={{
              display: 'flex',
              alignItems: 'center',
              justifyContent: 'space-between',
              gap: 12,
            }}
          >
            <span
              style={{
                fontSize: 26,
                fontWeight: 700,
                color: COLOR.text,
                whiteSpace: 'nowrap',
                overflow: 'hidden',
                textOverflow: 'ellipsis',
              }}
            >
              {m.name}
            </span>
            <span
              style={{
                flexShrink: 0,
                fontFamily: FONT.mono,
                fontSize: 12,
                letterSpacing: 1,
                color: badge.color,
                border: `1px solid ${rgba(badge.color, 0.5)}`,
                borderRadius: 6,
                padding: '2px 8px',
                opacity: badge.opacity,
              }}
            >
              {badge.text}
            </span>
          </div>

          {m.note ? (
            <div
              style={{
                marginTop: 8,
                fontSize: 16,
                lineHeight: 1.4,
                color: COLOR.textDim,
                minHeight: 22,
              }}
            >
              {m.note}
            </div>
          ) : null}

          <div style={{marginTop: 'auto', paddingTop: 20}}>
            <div
              style={{
                fontFamily: FONT.mono,
                fontSize: 12,
                letterSpacing: 1.5,
                color: COLOR.textFaint,
                marginBottom: 10,
              }}
            >
              工具集 · {m.tools.length}
            </div>
            <div style={{display: 'flex', flexWrap: 'wrap', gap: 8}}>
              {m.tools.map((t) => (
                <span
                  key={t}
                  style={{
                    fontFamily: FONT.mono,
                    fontSize: 13,
                    color: on ? COLOR.text : COLOR.textDim,
                    background: TAG_BG,
                    border: `1px solid ${TAG_BORDER}`,
                    borderRadius: 6,
                    padding: '4px 9px',
                    whiteSpace: 'nowrap',
                  }}
                >
                  {t}
                </span>
              ))}
            </div>
          </div>
        </div>
      );
    })}
  </div>
);
