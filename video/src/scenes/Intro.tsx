import {AbsoluteFill, interpolate, useCurrentFrame} from 'remotion';
import React from 'react';
import {COLOR, EASE, FONT, SIZE} from '../theme';

// 01 开场
// 结构：Lumina + 定语 → 收线 → 原话（两行）→ 手动挡落版
// 时长 12s（360 帧），原话需要读的时间

export const Intro: React.FC = () => {
  const frame = useCurrentFrame();

  // 三条线入场（0-30）
  const lineIn = (i: number) =>
    interpolate(frame, [i * 6, i * 6 + 22], [0, 1], {
      extrapolateLeft: 'clamp',
      extrapolateRight: 'clamp',
      easing: EASE.out,
    });

  // 三条线收向中心（36-64）
  const merge = interpolate(frame, [36, 64], [0, 1], {
    extrapolateLeft: 'clamp',
    extrapolateRight: 'clamp',
    easing: EASE.inOut,
  });

  // Lumina 主字（64-90）
  const luminaIn = interpolate(frame, [64, 90], [0, 1], {
    extrapolateLeft: 'clamp',
    extrapolateRight: 'clamp',
    easing: EASE.out,
  });

  // 定语打字：你唯一需要的那个 Agent（92-134）
  const sub = '你唯一需要的那个 Agent';
  const subP = interpolate(frame, [92, 134], [0, 1], {
    extrapolateLeft: 'clamp',
    extrapolateRight: 'clamp',
  });

  // 主句退到上方（140-166）
  const pushUp = interpolate(frame, [140, 166], [0, 1], {
    extrapolateLeft: 'clamp',
    extrapolateRight: 'clamp',
    easing: EASE.inOut,
  });

  // 原话第一行（170-206）
  const q1 = interpolate(frame, [170, 206], [0, 1], {
    extrapolateLeft: 'clamp',
    extrapolateRight: 'clamp',
    easing: EASE.out,
  });

  // 原话第二行（212-250）
  const q2 = interpolate(frame, [212, 250], [0, 1], {
    extrapolateLeft: 'clamp',
    extrapolateRight: 'clamp',
    easing: EASE.out,
  });

  // 三条短杠（254-284）
  const bars = interpolate(frame, [254, 284], [0, 1], {
    extrapolateLeft: 'clamp',
    extrapolateRight: 'clamp',
    easing: EASE.out,
  });

  // 落版（292-326）
  const tagline = interpolate(frame, [292, 326], [0, 1], {
    extrapolateLeft: 'clamp',
    extrapolateRight: 'clamp',
    easing: EASE.out,
  });

  const typed = (text: string, p: number) =>
    text.slice(0, Math.floor(text.length * p));

  // 主句区整体上移
  const titleY = -pushUp * 430;

  return (
    <AbsoluteFill
      style={{
        backgroundColor: COLOR.bg,
        fontFamily: FONT.family,
        overflow: 'hidden',
      }}
    >
      {/* ── 主句区：三条线 + Lumina + 定语 ── */}
      <div
        style={{
          position: 'absolute',
          left: 0,
          top: 0,
          width: 1920,
          height: 1080,
          transform: `translateY(${titleY}px)`,
        }}
      >
        {/* 三条线，收向中心 */}
        {[
          {color: COLOR.accentWarm, y: 430},
          {color: COLOR.accent, y: 490},
          {color: COLOR.accentGreen, y: 550},
        ].map((l, i) => {
          const p = lineIn(i);
          const len = interpolate(p, [0, 1], [0, 520]);
          const dx = interpolate(merge, [0, 1], [0, 180]);
          const shrink = interpolate(merge, [0, 0.7, 1], [1, 1, 0]);
          return (
            <div
              key={i}
              style={{
                position: 'absolute',
                left: 300 + dx,
                top: l.y,
                width: len * shrink,
                height: 2,
                background: `linear-gradient(90deg, ${l.color}00, ${l.color})`,
                opacity: p * shrink,
              }}
            />
          );
        })}

        {/* Lumina */}
        <div
          style={{
            position: 'absolute',
            top: 380,
            width: '100%',
            textAlign: 'center',
            fontSize: SIZE.h1,
            fontWeight: 700,
            color: COLOR.text,
            letterSpacing: 10,
            opacity: luminaIn,
            transform: `translateY(${(1 - luminaIn) * 18}px)`,
            filter: `blur(${(1 - luminaIn) * 6}px)`,
          }}
        >
          Lumina
        </div>

        {/* 定语 */}
        <div
          style={{
            position: 'absolute',
            top: 506,
            width: '100%',
            textAlign: 'center',
            fontSize: SIZE.h3,
            color: COLOR.textDim,
            letterSpacing: 2,
            opacity: subP,
            transform: `translateY(${(1 - subP) * 12}px)`,
          }}
        >
          {typed(sub, subP)}
          <span style={{opacity: subP < 1 ? 1 : 0, color: COLOR.accent}}>|</span>
        </div>
      </div>

      {/* ── 原话 ── */}
      <div
        style={{
          position: 'absolute',
          left: 0,
          top: 300,
          width: '100%',
          textAlign: 'center',
        }}
      >
        <div
          style={{
            fontSize: 56,
            fontWeight: 600,
            color: COLOR.text,
            lineHeight: 1.55,
            opacity: q1,
            transform: `translateY(${(1 - q1) * 18}px)`,
          }}
        >
          当你不把 AI 当 <span style={{color: COLOR.accentRed}}>AGI</span>，
        </div>

        <div
          style={{
            fontSize: 56,
            fontWeight: 600,
            color: COLOR.text,
            lineHeight: 1.55,
            marginTop: 16,
            opacity: q2,
            transform: `translateY(${(1 - q2) * 18}px)`,
          }}
        >
          就能发现 —— <span style={{color: COLOR.accentGreen}}>退一步，海阔天空</span>
        </div>

        {/* 三条短杠 */}
        <div
          style={{
            display: 'flex',
            gap: 12,
            justifyContent: 'center',
            marginTop: 44,
            opacity: bars,
          }}
        >
          {[COLOR.accentWarm, COLOR.accent, COLOR.accentGreen].map((c, i) => (
            <div
              key={i}
              style={{
                width: 64,
                height: 3,
                borderRadius: 2,
                background: c,
                opacity: 0.8,
                transform: `scaleX(${bars})`,
              }}
            />
          ))}
        </div>
      </div>

      {/* ── 落版 ── */}
      <div
        style={{
          position: 'absolute',
          bottom: 120,
          width: '100%',
          textAlign: 'center',
          opacity: tagline,
          transform: `translateY(${(1 - tagline) * 14}px)`,
        }}
      >
        <div
          style={{
            fontSize: SIZE.h2,
            fontWeight: 700,
            color: COLOR.text,
            letterSpacing: 8,
          }}
        >
          手动挡 Agent
        </div>
        <div
          style={{
            fontSize: SIZE.small,
            color: COLOR.textFaint,
            marginTop: 12,
            letterSpacing: 4,
          }}
        >
          下面，请欣赏
        </div>
      </div>
    </AbsoluteFill>
  );
};
