// 上下文块堆叠：竖直排列的多个块 + 每块的价值 + 压缩文档。
//
// 对应 DESIGN.md：
//   「如果这样往后开发，前后面的调查过程的上下文是用不到的，所以得压缩」
//   「如果你直接压缩，那么会得到一个压缩文档，并且可能会缺少关键信息」
//
// 和 ContextCompare 同一套路子：内容随 action 进 state（见 contextStackActions），
// 组件只认 (state, time)，塌缩 / 长出 / 变红全部按时差推算，不存进度。
// 文字不做 scale / blur，位移一律取整。

import React from 'react';
import {interpolate, interpolateColors} from 'remotion';
import {COLOR, EASE, FONT, SIZE} from '../theme';

export type BlockMark = 'keep' | 'exclude' | 'brief';

export type StackBlock = {
  id: string;
  kind: 'turn' | 'doc';
  label: string;
  meta: string;
  /** 这块上下文占多少 k tokens —— 块的高度就是它，不用让人去读数字 */
  tokens?: number;
  /** 这块上下文的价值 */
  value: string;
  /** 被挂上的评语，flag 之后才有 */
  flag?: {note: string; at: number};
  /** Lumina 的三种处置：保留原文 / 不进上下文 / 压成一行 */
  mark?: {kind: BlockMark; at: number};
  /** 压缩文档记着原块 id，撤销时按它恢复 */
  restore?: string[];
  bornFrame: number;
  /** 被压缩 / 删除的时刻；有值就是在塌缩 */
  deadFrame?: number;
  /** 摇晃开始的时刻：装不下的时候抖一下 */
  swingAt?: number;
};

export type StackState = {blocks: StackBlock[]};

/** 没给 tokens 的块用老高度（TravelDemo 那种窄版面） */
const BLOCK_H = 78;

/**
 * 高度 = 底高 + 每 1k token 加 12px。
 * 「块有多大」本身就是上下文占用：调查那块的面积，一眼就知道它最贵。
 *
 * 但有下限：块的上下要留白，两行字（label + meta）得装得下，
 * 否则 token 少的块会被压成一条，字直接顶到边框上。
 */
const BASE_H = 114;
const PER_K = 10;
export const heightOf = (tokens?: number, fontSize: number = SIZE.text) => {
  if (tokens === undefined) return BLOCK_H;
  // 一行字 + 上下各 26 的留白；字再大也不会贴到边框上
  const min = Math.round(fontSize * 1.2 + 52);
  return Math.max(min, Math.round(BASE_H + tokens * PER_K));
};

const GAP = 20;

/** 三种标记：颜色 + 徽标文案 */
const MARK_STYLE = {
  keep: {color: COLOR.accentGreen, label: '保留原文'},
  exclude: {color: COLOR.accentRed, label: '不进上下文'},
  brief: {color: COLOR.accent, label: '压成一行'},
} as const;

const clamp01 = (v: number) => Math.min(1, Math.max(0, v));
const ease = (v: number) =>
  interpolate(clamp01(v), [0, 1], [0, 1], {easing: EASE.out});

export const ContextStack: React.FC<{
  state: StackState;
  /** 当前帧：和 state 里的 bornFrame / deadFrame 是同一套坐标 */
  time: number;
  width?: number;
  /** 块内字号：宽版块要放大，窄版面沿用老值 */
  fontSize?: number;
  /** 可视高度：块多了一屏放不下，整列就往上滚，效果同列表跟到最新 */
  maxHeight?: number;
}> = ({state, time, width = 560, fontSize = SIZE.text, maxHeight}) => {
  // 每块这一刻多高先算出来：滚动位置要用总高，不能等渲染完再量
  const rows = state.blocks.map((b, i) => {
    const inP = ease((time - b.bornFrame) / 18);

    // 块该多高：原样 → 被打标记 → 被压掉，三段都由时间推算
    const fullH = heightOf(b.tokens, fontSize);
    const markH =
      b.mark?.kind === 'exclude'
        ? 0
        : b.mark?.kind === 'brief'
          ? heightOf(0.3, fontSize)
          : fullH;
    const markP = b.mark ? ease((time - b.mark.at) / 20) : 0;
    // 塌缩统一 26 帧：所有块从一个时刻开始、一起压下去，不是排队消失
    const deadP =
      b.deadFrame === undefined ? 0 : ease((time - b.deadFrame) / 26);
    const flagP = b.flag ? ease((time - b.flag.at) / 16) : 0;

    // 高度也乘 inP：块是「长出来」的，整列上移才不会一跳
    const h = Math.round((fullH + (markH - fullH) * markP) * (1 - deadP) * inP);

    // 它是不是「最新那块」：下一块一冒出来，这块就退到次要——
    // 字缩回去、颜色变浅。没有下一块（Infinity）就一直是 0。
    const nextBorn = state.blocks[i + 1]?.bornFrame ?? Number.POSITIVE_INFINITY;
    const demoteP = ease((time - nextBorn) / 20);
    const hot = inP * (1 - demoteP) * (1 - deadP);

    // 左右摇：36 帧内衰减，被 flag 红框圈着一起抖
    const swingT = b.swingAt === undefined ? -1 : time - b.swingAt;
    const shakeX =
      swingT < 0 || swingT > 36
        ? 0
        : Math.round(Math.sin(swingT * 0.92) * 16 * (1 - swingT / 36));

    return {b, inP, markP, deadP, flagP, h, hot, shakeX};
  });

  // 塌干净的块不留间距，退场之后底下不会空一格
  const shown = rows.filter((r) => r.h > 0);
  const contentH =
    shown.reduce((n, r) => n + r.h, 0) + Math.max(0, shown.length - 1) * GAP;

  // 不满一屏就居中，超了就贴底——跟列表自动滚到最新是一个意思
  const offset =
    maxHeight === undefined
      ? 0
      : Math.round(
          contentH <= maxHeight
            ? (maxHeight - contentH) / 2
            : maxHeight - contentH,
        );

  return (
    <div
      style={{
        position: 'relative',
        width,
        height: maxHeight ?? undefined,
        overflow: maxHeight === undefined ? 'visible' : 'hidden',
      }}
    >
      <div
        style={{
          position: maxHeight === undefined ? 'relative' : 'absolute',
          top: 0,
          left: 0,
          display: 'flex',
          flexDirection: 'column',
          alignItems: 'flex-start',
          width,
          transform:
            maxHeight === undefined ? undefined : `translateY(${offset}px)`,
        }}
      >
        {rows.map(({b, inP, markP, deadP, flagP, h, hot, shakeX}) => {
          const body = Math.max(0, h - 6);

          // 最新那块字号最大、颜色最亮；被后来者挤下去的，缩回 0.82 倍并变浅
          const fs = Math.round(fontSize * (0.82 + 0.43 * hot));

          const isDoc = b.kind === 'doc';
          const mark = b.mark ? MARK_STYLE[b.mark.kind] : undefined;
          const accent = flagP > 0.5
            ? COLOR.accentRed
            : mark
              ? mark.color
              : isDoc
                ? COLOR.accentWarm
                : COLOR.border;

          return (
            <div
              key={b.id}
              style={{
                height: h,
                marginBottom: h > 0 ? GAP : 0,
                overflow: 'hidden',
                opacity: inP * (1 - deadP),
                transform: `translateX(${shakeX}px) translateY(${Math.round((1 - inP) * 16)}px)`,
              }}
            >
              <div style={{display: 'flex', alignItems: 'center', height: '100%'}}>
              {/* 左侧色条：平时淡，打了标记才亮起来 */}
              <div
                style={{
                  width: 4,
                  height: Math.round(body * 0.72),
                  borderRadius: 2,
                  marginRight: 16,
                  background: accent,
                  opacity: mark ? markP : 0.4,
                }}
              />
              <div
                style={{
                  width,
                  height: body,
                  boxSizing: 'border-box',
                  borderRadius: 12,
                  border: isDoc ? `1px dashed ${accent}` : `1px solid ${accent}`,
                  background: isDoc ? `${accent}14` : COLOR.panel,
                  padding: '0 46px',
                  display: 'flex',
                  alignItems: 'center',
                  justifyContent: 'space-between',
                  gap: 24,
                }}
              >
                {/* 一行装完：label 和 meta 横排，块里才有上下留白 */}
                <div style={{display: 'flex', alignItems: 'baseline', gap: 24}}>
                  <div
                    style={{
                      fontSize: fs,
                      fontWeight: 600,
                      letterSpacing: isDoc ? 1 : 0,
                      color: isDoc
                        ? accent
                        : interpolateColors(hot, [0, 1], [COLOR.textDim, COLOR.text]),
                    }}
                  >
                    {b.label}
                  </div>
                  <div
                    style={{
                      fontFamily: FONT.mono,
                      fontSize: Math.round(fs * 0.64),
                      color: COLOR.textFaint,
                    }}
                  >
                    {b.meta}
                  </div>
                </div>
                <div style={{display: 'flex', alignItems: 'center', gap: 16}}>
                  {mark ? (
                    <div
                      style={{
                        fontSize: Math.round(fs * 0.66),
                        color: mark.color,
                        border: `1px solid ${mark.color}`,
                        borderRadius: 999,
                        padding: '3px 14px',
                        opacity: markP,
                        whiteSpace: 'nowrap',
                      }}
                    >
                      {mark.label}
                    </div>
                  ) : null}
                  {/* 压缩文档被挂上评语时，红字顶掉 token 数 */}
                  {b.flag ? (
                    <div
                      style={{
                        fontSize: Math.round(fs * 0.62),
                        color: COLOR.accentRed,
                        opacity: flagP,
                        whiteSpace: 'nowrap',
                      }}
                    >
                      {b.flag.note}
                    </div>
                  ) : (
                    <div
                      style={{
                        fontFamily: FONT.mono,
                        fontSize: Math.round(fs * 0.6),
                        color: interpolateColors(hot, [0, 1], [COLOR.textFaint, COLOR.textDim]),
                        whiteSpace: 'nowrap',
                      }}
                    >
                      {b.tokens === undefined ? '' : `${b.tokens.toFixed(1)}k`}
                    </div>
                  )}
                </div>
              </div>
            </div>
          </div>
          );
        })}
      </div>
    </div>
  );
};
