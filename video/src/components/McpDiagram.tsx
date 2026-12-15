// MCP 的反例：一个服务，多个 Agent 去连它。
// 方向和我们相反 —— 是 Agent 主动去连一个服务端。
// 颜色全部取自 theme.ts。

import React from 'react';
import {interpolate} from 'remotion';
import {COLOR, EASE, FONT, HEIGHT, WIDTH} from '../theme';

const clamp = {extrapolateLeft: 'clamp', extrapolateRight: 'clamp'} as const;
const ease = (v: number) =>
  interpolate(Math.max(0, Math.min(1, v)), [0, 1], [0, 1], {
    ...clamp,
    easing: EASE.out,
  });

const rgba = (hex: string, a: number) => {
  const n = parseInt(hex.slice(1), 16);
  return `rgba(${(n >> 16) & 255}, ${(n >> 8) & 255}, ${n & 255}, ${a})`;
};

const AGENTS = ['Agent 1', 'Agent 2', 'Agent 3'];

const AX = 220;
const AW = 300;
const AH = 100;
const AY = 340;
const GAP = 150;
const SX = 1120;
const SW = 420;
const SH = 260;
const SY = 400;

export const McpDiagram: React.FC<{t: number}> = ({t}) => {
  const p = ease((t - 30) / 70);
  const boxIn = ease((t - 10) / 20);

  return (
    <div style={{position: 'absolute', inset: 0, fontFamily: FONT.family}}>
      <div
        style={{
          position: 'absolute',
          left: 0,
          right: 0,
          top: 150,
          textAlign: 'center',
          fontSize: 46,
          fontWeight: 700,
          color: COLOR.text,
          opacity: boxIn,
        }}
      >
        MCP：一个服务，多个 Agent 去连它
      </div>

      <svg width={WIDTH} height={HEIGHT} style={{position: 'absolute', inset: 0}}>
        {AGENTS.map((_, i) => {
          const y1 = AY + i * (AH + GAP) + AH / 2;
          const y2 = SY + SH * (0.25 + i * 0.25);
          const mx = (AX + AW + SX) / 2;
          return (
            <g key={i}>
              <path
                d={`M ${AX + AW} ${y1} C ${mx} ${y1}, ${mx} ${y2}, ${SX} ${y2}`}
                fill="none"
                stroke={COLOR.accent}
                strokeWidth={3}
                pathLength={1}
                strokeDasharray={1}
                strokeDashoffset={1 - p}
              />
              <path
                d={`M ${SX} ${y2} l -14 -8 l 0 16 z`}
                fill={COLOR.accent}
                opacity={p >= 1 ? 1 : 0}
              />
            </g>
          );
        })}
      </svg>

      {AGENTS.map((a, i) => (
        <div
          key={a}
          style={{
            position: 'absolute',
            left: AX,
            top: AY + i * (AH + GAP),
            width: AW,
            height: AH,
            borderRadius: 12,
            border: `1px solid ${COLOR.border}`,
            background: COLOR.panel,
            display: 'flex',
            alignItems: 'center',
            justifyContent: 'center',
            fontSize: 26,
            color: COLOR.text,
            opacity: boxIn,
          }}
        >
          {a}
        </div>
      ))}

      <div
        style={{
          position: 'absolute',
          left: SX,
          top: SY,
          width: SW,
          height: SH,
          borderRadius: 14,
          border: `1.5px solid ${COLOR.accent}`,
          background: rgba(COLOR.accent, 0.1),
          display: 'flex',
          flexDirection: 'column',
          alignItems: 'center',
          justifyContent: 'center',
          gap: 10,
          opacity: boxIn,
        }}
      >
        <div style={{fontSize: 30, fontWeight: 700, color: COLOR.text}}>MCP Server</div>
        <div style={{fontFamily: FONT.mono, fontSize: 18, color: COLOR.textDim}}>
          一个服务 · 要部署 · 要鉴权
        </div>
      </div>

      <div
        style={{
          position: 'absolute',
          left: 0,
          right: 0,
          bottom: 150,
          textAlign: 'center',
          fontSize: 24,
          color: COLOR.textDim,
          opacity: ease((t - 120) / 30),
        }}
      >
        每个 Agent 各自配地址、各自配鉴权 —— 你的前端页面插不上手
      </div>
    </div>
  );
};
