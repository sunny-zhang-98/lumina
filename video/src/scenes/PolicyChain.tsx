import React from 'react';
import {AbsoluteFill, interpolate, useCurrentFrame} from 'remotion';
import {COLOR, EASE, FONT, SIZE} from '../theme';

// 09 策略链
// 装置：一条流水线，工具调用从左边进，串起若干 Lua 阀门
// 两轮演示：git status 全绿放行 / rm -rf 被红灯卡住
// 点题：danger 策略定义即生效，不用配置

const VALVES = [
  {name: 'fs_run_cmd_allow_cat', kind: 'whitelist'},
  {name: 'fs_run_cmd_allow_git_status', kind: 'whitelist'},
  {name: 'fs_run_command_danger', kind: 'danger'},
  {name: 'fs_run_command_danger_git', kind: 'danger'},
  {name: 'fs_run_cmd_allow_cargo_build', kind: 'whitelist'},
];

const PASS_WORD = 'git status';
const BLOCK_WORD = 'rm -rf /tmp';

const VALVE_W = 232;
const GAP = 46;

export const PolicyChain: React.FC = () => {
  const frame = useCurrentFrame();

  const headIn = interpolate(frame, [0, 18], [0, 1], {
    extrapolateLeft: 'clamp',
    extrapolateRight: 'clamp',
    easing: EASE.out,
  });

  const valvesIn = interpolate(frame, [12, 40], [0, 1], {
    extrapolateLeft: 'clamp',
    extrapolateRight: 'clamp',
    easing: EASE.out,
  });

  // 第一轮：git status 流过
  const passX = interpolate(frame, [56, 150], [0, 1], {
    extrapolateLeft: 'clamp',
    extrapolateRight: 'clamp',
    easing: EASE.inOut,
  });

  // 阀门点亮：按 token 位置推进
  const valveLit = (i: number) => {
    const pos = i / VALVES.length;
    return interpolate(passX, [pos - 0.02, pos + 0.06], [0, 1], {
      extrapolateLeft: 'clamp',
      extrapolateRight: 'clamp',
    });
  };

  // 第二轮：rm -rf 被第三个阀门卡住
  const blockX = interpolate(frame, [176, 254], [0, 0.5], {
    extrapolateLeft: 'clamp',
    extrapolateRight: 'clamp',
    easing: EASE.inOut,
  });
  const blocked = frame > 246;
  const blockFlash = interpolate(frame, [246, 256, 268], [0, 1, 0.75], {
    extrapolateLeft: 'clamp',
    extrapolateRight: 'clamp',
  });

  const step1 = interpolate(frame, [40, 56], [0, 1], {
    extrapolateLeft: 'clamp',
    extrapolateRight: 'clamp',
  });
  const step2 = interpolate(frame, [160, 176], [0, 1], {
    extrapolateLeft: 'clamp',
    extrapolateRight: 'clamp',
  });
  const punch = interpolate(frame, [280, 304], [0, 1], {
    extrapolateLeft: 'clamp',
    extrapolateRight: 'clamp',
    easing: EASE.out,
  });

  const CY = 300;

  return (
    <AbsoluteFill
      style={{
        backgroundColor: COLOR.bg,
        fontFamily: FONT.family,
        padding: '54px 90px',
        overflow: 'hidden',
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
          09 · 策略
        </div>
        <div style={{fontSize: SIZE.h3, fontWeight: 700, color: COLOR.text}}>
          放行不是开关，是一条策略链
        </div>
      </div>

      {/* 流水线 */}
      <div style={{position: 'relative', height: 430, marginTop: 34, opacity: valvesIn}}>
        {/* 管道 */}
        <div
          style={{
            position: 'absolute',
            left: 0,
            right: 0,
            top: CY + 58,
            height: 3,
            background: `linear-gradient(90deg, ${COLOR.border}, ${COLOR.textFaint}, ${COLOR.border})`,
          }}
        />

        {/* 阀门 */}
        {VALVES.map((v, i) => {
          const lit = valveLit(i);
          const isGate = i === 2;
          const on = isGate && blocked ? 1 : lit;
          const color =
            isGate && blocked ? COLOR.accentRed : lit > 0.5 ? COLOR.accentGreen : COLOR.textFaint;
          return (
            <div
              key={v.name}
              style={{
                position: 'absolute',
                left: 30 + i * (VALVE_W + GAP),
                top: CY,
                width: VALVE_W,
              }}
            >
              {/* 阀门体 */}
              <div
                style={{
                  height: 116,
                  borderRadius: 12,
                  border: `2px solid ${color}`,
                  background: on > 0.5 ? `${color}1A` : '#11151D',
                  boxShadow:
                    isGate && blocked && blockFlash > 0
                      ? `0 0 ${blockFlash * 60}px ${COLOR.accentRed}`
                      : on > 0.5
                        ? `0 0 26px ${COLOR.accentGreen}44`
                        : 'none',
                  display: 'flex',
                  flexDirection: 'column',
                  justifyContent: 'center',
                  padding: '0 14px',
                  gap: 6,
                }}
              >
                <div
                  style={{
                    fontFamily: FONT.mono,
                    fontSize: 11,
                    letterSpacing: 1,
                    color: v.kind === 'danger' ? COLOR.accentRed : COLOR.accent,
                    opacity: 0.85,
                  }}
                >
                  {v.kind}
                </div>
                <div
                  style={{
                    fontFamily: FONT.mono,
                    fontSize: 13,
                    color: on > 0.5 ? COLOR.text : COLOR.textDim,
                    lineHeight: 1.35,
                    wordBreak: 'break-all',
                  }}
                >
                  {v.name}
                </div>
              </div>

              {/* 裁决结果 */}
              <div style={{height: 34, marginTop: 8, textAlign: 'center'}}>
                {isGate && blocked ? (
                  <div
                    style={{
                      fontFamily: FONT.mono,
                      fontSize: 14,
                      color: COLOR.accentRed,
                      opacity: 1,
                    }}
                  >
                    risky: 递归删除
                  </div>
                ) : lit > 0.6 ? (
                  <div
                    style={{
                      fontFamily: FONT.mono,
                      fontSize: 14,
                      color: COLOR.accentGreen,
                      opacity: lit,
                    }}
                  >
                    pass → 短路
                  </div>
                ) : null}
              </div>
            </div>
          );
        })}

        {/* 第一轮：git status 令牌 */}
        {frame < 168 ? (
          <div
            style={{
              position: 'absolute',
              top: CY + 36,
              left: passX * (VALVES.length * (VALVE_W + GAP) + 40) + 4,
              fontFamily: FONT.mono,
              fontSize: 19,
              padding: '8px 16px',
              borderRadius: 9,
              border: `1.5px solid ${COLOR.accentWarm}`,
              background: `${COLOR.accentWarm}22`,
              color: COLOR.accentWarm,
              opacity: step1,
              whiteSpace: 'nowrap',
              boxShadow: `0 0 24px ${COLOR.accentWarm}44`,
            }}
          >
            {PASS_WORD}
          </div>
        ) : null}

        {/* 第二轮：rm -rf 令牌（被卡住） */}
        {frame >= 168 ? (
          <div
            style={{
              position: 'absolute',
              top: CY + 36,
              left: Math.min(blockX, 0.5) * (VALVES.length * (VALVE_W + GAP) + 40) + 4,
              fontFamily: FONT.mono,
              fontSize: 19,
              padding: '8px 16px',
              borderRadius: 9,
              border: `1.5px solid ${COLOR.accentRed}`,
              background: `${COLOR.accentRed}22`,
              color: COLOR.accentRed,
              opacity: step2,
              whiteSpace: 'nowrap',
              boxShadow: `0 0 24px ${COLOR.accentRed}44`,
              transform: blocked ? 'translateY(0)' : 'none',
            }}
          >
            {BLOCK_WORD}
            {blocked ? (
              <span style={{marginLeft: 10, fontSize: 16}}>⛔</span>
            ) : null}
          </div>
        ) : null}

        {/* 入口标注 */}
        <div
          style={{
            position: 'absolute',
            left: 30,
            top: CY - 46,
            fontFamily: FONT.mono,
            fontSize: 12,
            color: COLOR.textFaint,
            letterSpacing: 2,
          }}
        >
          工具调用 →
        </div>
      </div>

      {/* 点题 */}
      <div
        style={{
          marginTop: 6,
          opacity: punch,
          display: 'flex',
          gap: 56,
          alignItems: 'flex-start',
        }}
      >
        <div style={{fontSize: 20, color: COLOR.text, width: 560, lineHeight: 1.65}}>
          <span style={{color: COLOR.accentGreen}}>whitelist</span> 命中就快速放行，不用你点确认；
          <br />
          <span style={{color: COLOR.accentRed}}>danger</span> 定义即生效，不需要任何配置。
        </div>
        <div
          style={{
            fontFamily: FONT.mono,
            fontSize: 15,
            color: COLOR.textDim,
            lineHeight: 1.9,
          }}
        >
          每条策略就是一段 Lua：
          <br />
          <span style={{color: COLOR.textFaint}}>
            function check(params) → pass / ask / deny
          </span>
          <br />
          <span style={{color: COLOR.textFaint}}>danger 返回 safe / risky</span>
          <br />
          测试用例跟着策略一起走，可以离线跑
        </div>
      </div>
    </AbsoluteFill>
  );
};
