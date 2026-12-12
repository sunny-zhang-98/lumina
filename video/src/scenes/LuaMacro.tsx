import React from 'react';
import {AbsoluteFill, interpolate, useCurrentFrame} from 'remotion';
import {COLOR, EASE, FONT, SIZE} from '../theme';

// 11 Lua 工具宏
// 装置：一长串工具被一根 Lua 管道吸进去，收成一个胶囊
// 参数从 6 → 1，确认从 3 → 0

const CHAIN = ['fs.read_file', 'fs.grep', 'fs.list_dir', 'fs.read_many', 'fs.write_file', 'fs.run_command'];

export const LuaMacro: React.FC = () => {
  const frame = useCurrentFrame();

  const headIn = interpolate(frame, [0, 18], [0, 1], {
    extrapolateLeft: 'clamp',
    extrapolateRight: 'clamp',
    easing: EASE.out,
  });

  const chipsIn = interpolate(frame, [14, 36], [0, 1], {
    extrapolateLeft: 'clamp',
    extrapolateRight: 'clamp',
    easing: EASE.out,
  });

  // 被吸走
  const suck = interpolate(frame, [70, 116], [0, 1], {
    extrapolateLeft: 'clamp',
    extrapolateRight: 'clamp',
    easing: EASE.inOut,
  });

  // 胶囊成型
  const capsule = interpolate(frame, [116, 146], [0, 1], {
    extrapolateLeft: 'clamp',
    extrapolateRight: 'clamp',
    easing: EASE.out,
  });

  // 数字对比
  const numP = interpolate(frame, [150, 186], [0, 1], {
    extrapolateLeft: 'clamp',
    extrapolateRight: 'clamp',
    easing: EASE.out,
  });
  const params = Math.round(interpolate(numP, [0, 1], [6, 1], {extrapolateRight: 'clamp'}));
  const confirms = Math.round(interpolate(numP, [0, 1], [3, 0], {extrapolateRight: 'clamp'}));

  const punch = interpolate(frame, [196, 222], [0, 1], {
    extrapolateLeft: 'clamp',
    extrapolateRight: 'clamp',
    easing: EASE.out,
  });

  return (
    <AbsoluteFill
      style={{
        backgroundColor: COLOR.bg,
        fontFamily: FONT.family,
        padding: '58px 100px',
      }}
    >
      <div style={{opacity: headIn}}>
        <div
          style={{
            fontFamily: FONT.mono,
            fontSize: 16,
            letterSpacing: 4,
            color: COLOR.accent,
            marginBottom: 10,
          }}
        >
          11 · 沉淀
        </div>
        <div style={{fontSize: SIZE.h3, fontWeight: 700, color: COLOR.text}}>
          常连着调的那几步，收成一个工具
        </div>
      </div>

      {/* 管道 + 工具链 */}
      <div style={{position: 'relative', height: 380, marginTop: 40}}>
        {/* 工具链 */}
        <div
          style={{
            position: 'absolute',
            left: 0,
            top: 120,
            display: 'flex',
            flexDirection: 'column',
            gap: 10,
          }}
        >
          {CHAIN.map((t, i) => {
            const delay = i * 0.06;
            const p = interpolate(suck, [delay, delay + 0.5], [1, 0], {
              extrapolateLeft: 'clamp',
              extrapolateRight: 'clamp',
              easing: EASE.inOut,
            });
            return (
              <div
                key={t}
                style={{
                  fontFamily: FONT.mono,
                  fontSize: 18,
                  padding: '7px 15px',
                  borderRadius: 8,
                  border: `1px solid ${COLOR.border}`,
                  background: COLOR.panel,
                  color: COLOR.textDim,
                  width: 300,
                  opacity: chipsIn * p,
                  transform: `translateX(${(1 - p) * 260}px) scale(${0.6 + p * 0.4})`,
                }}
              >
                {t}
              </div>
            );
          })}
        </div>

        {/* 吸管 */}
        <svg
          width={900}
          height={380}
          style={{position: 'absolute', left: 300, top: 0, pointerEvents: 'none'}}
        >
          {CHAIN.map((_, i) => {
            const y = 138 + i * 47;
            return (
              <path
                key={i}
                d={`M 0 ${y} C 160 ${y}, 200 200, 340 200`}
                fill="none"
                stroke={COLOR.accentPurple}
                strokeWidth={1.6}
                opacity={0.35 * suck}
                strokeDasharray="5 7"
              />
            );
          })}
        </svg>

        {/* Lua 胶囊 */}
        <div
          style={{
            position: 'absolute',
            left: 660,
            top: 150,
            width: 320,
            opacity: capsule,
            transform: `scale(${0.7 + capsule * 0.3})`,
          }}
        >
          <div
            style={{
              borderRadius: 999,
              border: `2px solid ${COLOR.accentPurple}`,
              background: `${COLOR.accentPurple}18`,
              boxShadow: `0 0 40px ${COLOR.accentPurple}44`,
              padding: '18px 26px',
              textAlign: 'center',
            }}
          >
            <div
              style={{
                fontFamily: FONT.mono,
                fontSize: 12,
                color: COLOR.accentPurple,
                letterSpacing: 2,
              }}
            >
              lua tool
            </div>
            <div style={{fontSize: 24, fontWeight: 700, color: COLOR.text, marginTop: 4}}>
              ship_it
            </div>
            <div
              style={{
                fontFamily: FONT.mono,
                fontSize: 12,
                color: COLOR.textFaint,
                marginTop: 6,
              }}
            >
              parameters: {'{ msg }'}
            </div>
          </div>
          <div
            style={{
              marginTop: 14,
              textAlign: 'center',
              fontFamily: FONT.mono,
              fontSize: 13,
              color: COLOR.accentGreen,
              opacity: capsule,
            }}
          >
            放行策略只需要认这一个名字
          </div>
        </div>
      </div>

      {/* 参数对比 */}
      <div
        style={{
          display: 'flex',
          gap: 70,
          opacity: numP,
          marginTop: 4,
          alignItems: 'baseline',
        }}
      >
        <div>
          <div style={{fontFamily: FONT.mono, fontSize: 13, color: COLOR.textFaint}}>
            模型要填的参数
          </div>
          <div style={{display: 'flex', alignItems: 'baseline', gap: 10, marginTop: 4}}>
            <span style={{fontSize: 54, fontWeight: 700, color: COLOR.textDim}}>6</span>
            <span style={{fontSize: 26, color: COLOR.textFaint}}>→</span>
            <span style={{fontSize: 54, fontWeight: 700, color: COLOR.accentPurple}}>{params}</span>
          </div>
        </div>
        <div>
          <div style={{fontFamily: FONT.mono, fontSize: 13, color: COLOR.textFaint}}>
            要点的确认
          </div>
          <div style={{display: 'flex', alignItems: 'baseline', gap: 10, marginTop: 4}}>
            <span style={{fontSize: 54, fontWeight: 700, color: COLOR.textDim}}>3</span>
            <span style={{fontSize: 26, color: COLOR.textFaint}}>→</span>
            <span style={{fontSize: 54, fontWeight: 700, color: COLOR.accentGreen}}>{confirms}</span>
          </div>
        </div>
      </div>

      <div
        style={{
          position: 'absolute',
          bottom: 52,
          width: '100%',
          left: 0,
          textAlign: 'center',
          opacity: punch,
          fontSize: 20,
          color: COLOR.textDim,
        }}
      >
        少参数、好放行、跑得稳 —— 标准化的事，就别让模型每次重新拼
      </div>
    </AbsoluteFill>
  );
};
