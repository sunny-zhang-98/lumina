import React from 'react';
import {AbsoluteFill, interpolate, useCurrentFrame} from 'remotion';
import {COLOR, EASE, FONT, SIZE} from '../theme';

// 13 收尾
// 三条线重新汇聚，落一句话

export const Ending: React.FC = () => {
  const frame = useCurrentFrame();

  const fade = interpolate(frame, [0, 20], [0, 1], {
    extrapolateLeft: 'clamp',
    extrapolateRight: 'clamp',
  });

  const converge = interpolate(frame, [16, 60], [0, 1], {
    extrapolateLeft: 'clamp',
    extrapolateRight: 'clamp',
    easing: EASE.inOut,
  });

  const line1 = interpolate(frame, [66, 92], [0, 1], {
    extrapolateLeft: 'clamp',
    extrapolateRight: 'clamp',
    easing: EASE.out,
  });
  const line2 = interpolate(frame, [96, 124], [0, 1], {
    extrapolateLeft: 'clamp',
    extrapolateRight: 'clamp',
    easing: EASE.out,
  });
  const mark = interpolate(frame, [136, 164], [0, 1], {
    extrapolateLeft: 'clamp',
    extrapolateRight: 'clamp',
    easing: EASE.out,
  });

  return (
    <AbsoluteFill
      style={{
        backgroundColor: COLOR.bg,
        fontFamily: FONT.family,
        justifyContent: 'center',
        alignItems: 'center',
      }}
    >
      {/* 三条线汇聚 */}
      <svg
        width={1920}
        height={1080}
        style={{position: 'absolute', left: 0, top: 0, opacity: fade}}
      >
        {[
          {c: COLOR.accentWarm, y: 300},
          {c: COLOR.accent, y: 340},
          {c: COLOR.accentGreen, y: 380},
        ].map((l, i) => {
          const x1 = 360;
          const x2 = 960;
          const y1 = l.y;
          const y2 = interpolate(converge, [0, 1], [l.y, 340]);
          const xEnd = interpolate(converge, [0, 1], [x1, x2]);
          return (
            <line
              key={i}
              x1={x1}
              y1={y1}
              x2={xEnd}
              y2={y2}
              stroke={l.c}
              strokeWidth={2}
              opacity={0.85 * (1 - converge * 0.3)}
            />
          );
        })}
      </svg>

      <div style={{textAlign: 'center', marginTop: 40}}>
        <div
          style={{
            fontSize: SIZE.h2,
            fontWeight: 700,
            color: COLOR.text,
            opacity: line1,
            transform: `translateY(${(1 - line1) * 14}px)`,
          }}
        >
          让人进化
        </div>
        <div
          style={{
            fontSize: SIZE.h2,
            fontWeight: 700,
            color: COLOR.accent,
            opacity: line2,
            marginTop: 8,
            transform: `translateY(${(1 - line2) * 14}px)`,
          }}
        >
          而不是 Agent
        </div>

        <div
          style={{
            marginTop: 60,
            opacity: mark,
            display: 'flex',
            alignItems: 'center',
            justifyContent: 'center',
            gap: 22,
            fontFamily: FONT.mono,
            fontSize: 17,
            color: COLOR.textFaint,
            letterSpacing: 1,
          }}
        >
          <span>Lumina</span>
          <span style={{width: 1, height: 14, background: COLOR.border}} />
          <span>Rust 内嵌网页</span>
          <span style={{width: 1, height: 14, background: COLOR.border}} />
          <span>MIT</span>
        </div>
      </div>
    </AbsoluteFill>
  );
};
