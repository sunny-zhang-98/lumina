// 片尾：还有灵感没落地 → 缺一份动力 → 所以开源。
//
// 三句逐行说出，最后定格项目名、logo 和地址。

import React from 'react';
import {AbsoluteFill, interpolate, useCurrentFrame} from 'remotion';
import {LogoMark} from '../components/LogoMark';
import {COLOR, EASE, FONT} from '../theme';

const CLAMP = {extrapolateLeft: 'clamp', extrapolateRight: 'clamp'} as const;

const ease = (t: number, a: number, b: number) =>
  interpolate(t, [a, b], [0, 1], {...CLAMP, easing: EASE.out});

const LINES = [
  '关于这个项目，我还有很多灵感和设计没有落地',
  '我想实现它们，但我缺一份支撑我做下去的动力',
  '所以我把它开源出来，希望得到大家的认可和支持',
];

const T_LINE = [0, 120, 240];
const T_DIM = 360;
const T_FINAL = 400;

export const OUTRO_DEMO_FRAMES = 620;

export const OutroDemo: React.FC = () => {
  const frame = useCurrentFrame();

  const fadeIn = interpolate(frame, [0, 20], [0, 1], CLAMP);
  const linesOp = 1 - 0.82 * ease(frame, T_DIM, T_DIM + 40);
  const finalOp = ease(frame, T_FINAL, T_FINAL + 26);

  return (
    <AbsoluteFill style={{backgroundColor: COLOR.bg, opacity: fadeIn}}>
      <div
        style={{
          position: 'absolute',
          left: 0,
          right: 0,
          top: 200,
          display: 'flex',
          flexDirection: 'column',
          alignItems: 'center',
          gap: 32,
          opacity: linesOp,
        }}
      >
        {LINES.map((line, i) => {
          const a = ease(frame, T_LINE[i], T_LINE[i] + 26);
          return (
            <div
              key={line}
              style={{
                fontSize: 44,
                lineHeight: 1.4,
                color: COLOR.text,
                opacity: a,
                transform: `translateY(${Math.round((1 - a) * 10)}px)`,
              }}
            >
              {line}
            </div>
          );
        })}
      </div>

      <div
        style={{
          position: 'absolute',
          left: 0,
          right: 0,
          top: 540,
          display: 'flex',
          justifyContent: 'center',
          alignItems: 'center',
          gap: 44,
        }}
      >
        <LogoMark size={240} t={frame - T_FINAL} />

        <div style={{opacity: finalOp}}>
          <div
            style={{
              fontFamily: FONT.family,
              fontSize: 92,
              fontWeight: 700,
              letterSpacing: 6,
              color: COLOR.text,
              transform: `translateY(${Math.round((1 - finalOp) * 12)}px)`,
            }}
          >
            Lumina
          </div>
          <div
            style={{
              marginTop: 12,
              fontFamily: FONT.mono,
              fontSize: 28,
              color: COLOR.textDim,
            }}
          >
            github.com/sunny-zhang-98/lumina
          </div>
        </div>
      </div>
    </AbsoluteFill>
  );
};
