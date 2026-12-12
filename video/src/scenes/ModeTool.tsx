import React from 'react';
import {AbsoluteFill, interpolate, useCurrentFrame} from 'remotion';
import {COLOR, EASE, FONT, SIZE} from '../theme';

// 06 模式：一排开关，不是一个标签
// 左侧真实工具列表 + 右侧开关；AI 想自己选 → 被手按住；人点 → 路亮

const TOOLS = [
  'fs.read_file',
  'fs.glob',
  'fs.grep',
  'fs.list_dir',
  'fs.edit_file',
  'fs.write_file',
  'fs.delete_file',
  'fs.run_command',
];

// 模式 1：只读
const MODE_READONLY = [1, 1, 1, 1, 0, 0, 0, 0];
// 模式 2：审核式编辑
const MODE_REVIEW = [1, 1, 1, 1, 1, 1, 1, 0];
// 模式 3：Auto
const MODE_AUTO = [1, 1, 1, 1, 1, 1, 1, 1];

export const ModeTool: React.FC = () => {
  const frame = useCurrentFrame();

  const listIn = interpolate(frame, [0, 20], [0, 1], {
    extrapolateLeft: 'clamp',
    extrapolateRight: 'clamp',
    easing: EASE.out,
  });

  // 三次切模式
  const toReview = interpolate(frame, [70, 100], [0, 1], {
    extrapolateLeft: 'clamp',
    extrapolateRight: 'clamp',
    easing: EASE.inOut,
  });
  const toAuto = interpolate(frame, [130, 160], [0, 1], {
    extrapolateLeft: 'clamp',
    extrapolateRight: 'clamp',
    easing: EASE.inOut,
  });

  // 每个开关的当前值
  const sw = (i: number) => {
    const a = MODE_READONLY[i];
    const b = MODE_REVIEW[i];
    const c = MODE_AUTO[i];
    const ab = a + (b - a) * toReview;
    return ab + (c - ab) * toAuto;
  };

  const modeName =
    toAuto > 0.5 ? 'Auto' : toReview > 0.5 ? '审核式文件编辑' : '只读';
  const modeColor =
    toAuto > 0.5 ? COLOR.accentGreen : toReview > 0.5 ? COLOR.accent : COLOR.textDim;

  // Auto 扫描线
  const scan = interpolate(frame, [162, 200], [-1, 1.2], {
    extrapolateLeft: 'clamp',
    extrapolateRight: 'clamp',
    easing: EASE.inOut,
  });

  // 人类导航
  const navIn = interpolate(frame, [210, 232], [0, 1], {
    extrapolateLeft: 'clamp',
    extrapolateRight: 'clamp',
    easing: EASE.out,
  });
  // AI 想自己选 → 被按住
  const aiReach = interpolate(frame, [238, 256], [0, 1], {
    extrapolateLeft: 'clamp',
    extrapolateRight: 'clamp',
    easing: EASE.out,
  });
  const held = interpolate(frame, [258, 272], [0, 1], {
    extrapolateLeft: 'clamp',
    extrapolateRight: 'clamp',
    easing: EASE.inOut,
  });
  // 人点测试
  const pickTest = interpolate(frame, [292, 312], [0, 1], {
    extrapolateLeft: 'clamp',
    extrapolateRight: 'clamp',
    easing: EASE.inOut,
  });
  const otherFade = interpolate(frame, [300, 322], [0, 1], {
    extrapolateLeft: 'clamp',
    extrapolateRight: 'clamp',
    easing: EASE.inOut,
  });

  return (
    <AbsoluteFill
      style={{
        backgroundColor: COLOR.bg,
        fontFamily: FONT.family,
        padding: '64px 100px',
        display: 'flex',
      }}
    >
      {/* 左半：模式 = 一排开关 */}
      <div style={{width: 860}}>
        <div style={{opacity: listIn}}>
          <div
            style={{
              fontFamily: FONT.mono,
              fontSize: 16,
              letterSpacing: 4,
              color: COLOR.accent,
              marginBottom: 10,
            }}
          >
            05 · 能力
          </div>
          <div style={{fontSize: SIZE.h3, fontWeight: 700, color: COLOR.text}}>
            模式不是标签，是一排开关
          </div>
        </div>

        {/* 模式名 */}
        <div
          style={{
            marginTop: 26,
            display: 'inline-flex',
            alignItems: 'center',
            gap: 12,
            padding: '8px 18px',
            borderRadius: 10,
            border: `1px solid ${modeColor}88`,
            background: `${modeColor}18`,
            opacity: listIn,
          }}
        >
          <div style={{width: 8, height: 8, borderRadius: 4, background: modeColor}} />
          <div style={{fontSize: 20, color: modeColor, fontWeight: 600}}>{modeName}</div>
          <div style={{fontFamily: FONT.mono, fontSize: 13, color: COLOR.textFaint}}>
            current mode
          </div>
        </div>

        {/* 工具行 */}
        <div style={{marginTop: 22, position: 'relative'}}>
          {/* 扫描线 */}
          {scan > -1 && scan < 1.2 ? (
            <div
              style={{
                position: 'absolute',
                left: 0,
                right: -20,
                top: scan * 400,
                height: 3,
                background: `linear-gradient(90deg, transparent, ${COLOR.accentGreen}, transparent)`,
                boxShadow: `0 0 24px ${COLOR.accentGreen}`,
                opacity: 0.9,
              }}
            />
          ) : null}

          {TOOLS.map((t, i) => {
            const v = sw(i);
            const needsApprove = v > 0.5 && v < 0.99;
            return (
              <div
                key={t}
                style={{
                  display: 'flex',
                  alignItems: 'center',
                  height: 48,
                  gap: 16,
                  opacity: listIn * (0.45 + v * 0.55),
                  borderBottom: `1px solid ${COLOR.border}55`,
                }}
              >
                <div
                  style={{
                    fontFamily: FONT.mono,
                    fontSize: 18,
                    width: 300,
                    color: v > 0.5 ? COLOR.text : COLOR.textFaint,
                  }}
                >
                  {t}
                </div>

                {/* 开关 */}
                <div
                  style={{
                    width: 44,
                    height: 23,
                    borderRadius: 12,
                    background: v > 0.5 ? `${COLOR.accent}55` : '#2A3040',
                    border: `1px solid ${v > 0.5 ? COLOR.accent : '#333B4C'}`,
                    position: 'relative',
                  }}
                >
                  <div
                    style={{
                      position: 'absolute',
                      top: 2,
                      left: 2 + v * 21,
                      width: 17,
                      height: 17,
                      borderRadius: 9,
                      background: v > 0.5 ? COLOR.accent : '#5A6376',
                    }}
                  />
                </div>

                {/* 右侧状态 */}
                <div style={{width: 130, marginLeft: 'auto'}}>
                  {v < 0.01 ? (
                    <div style={{fontFamily: FONT.mono, fontSize: 13, color: COLOR.textFaint}}>
                      未授权
                    </div>
                  ) : needsApprove ? (
                    <div
                      style={{
                        fontFamily: FONT.mono,
                        fontSize: 13,
                        color: COLOR.accentWarm,
                        display: 'flex',
                        alignItems: 'center',
                        gap: 5,
                      }}
                    >
                      🔒 需确认
                    </div>
                  ) : (
                    <div style={{fontFamily: FONT.mono, fontSize: 13, color: COLOR.accentGreen}}>
                      免审执行
                    </div>
                  )}
                </div>
              </div>
            );
          })}
        </div>

        <div
          style={{
            marginTop: 18,
            fontSize: 17,
            color: COLOR.textFaint,
            opacity: listIn,
          }}
        >
          切一个模式，就是把这一排开关重新摆一遍
        </div>
      </div>

      {/* 右半：人类导航 */}
      <div style={{flex: 1, paddingLeft: 70, opacity: navIn}}>
        <div
          style={{
            fontFamily: FONT.mono,
            fontSize: 16,
            letterSpacing: 4,
            color: COLOR.accentWarm,
            marginBottom: 10,
          }}
        >
          06 · 导航
        </div>
        <div style={{fontSize: SIZE.h3, fontWeight: 700, color: COLOR.text}}>
          决策那一下，由人做
        </div>

        {/* 写完代码的消息 */}
        <div
          style={{
            marginTop: 34,
            padding: '14px 18px',
            borderRadius: 12,
            border: `1px solid ${COLOR.border}`,
            background: COLOR.panel,
            fontSize: 18,
            color: COLOR.textDim,
          }}
        >
          <div style={{fontFamily: FONT.mono, fontSize: 13, color: COLOR.accent}}>
            assistant · tool_use
          </div>
          <div style={{marginTop: 6}}>代码写完了，测试通过 3 / 3。</div>
        </div>

        {/* 分叉 */}
        <div style={{position: 'relative', height: 300, marginTop: 10}}>
          <svg width={780} height={300} style={{position: 'absolute', left: 0, top: 0}}>
            <path
              d="M 60 10 C 60 90, 220 90, 220 150"
              fill="none"
              stroke={pickTest > 0.5 ? COLOR.accentGreen : COLOR.textFaint}
              strokeWidth={2}
              opacity={1 - otherFade}
            />
            <path
              d="M 60 10 C 60 90, 220 90, 220 150"
              fill="none"
              stroke={COLOR.accentGreen}
              strokeWidth={3}
              pathLength={1}
              strokeDasharray="1 0"
              strokeDashoffset={1 - pickTest}
            />
            <path
              d="M 60 10 C 60 200, 480 150, 480 240"
              fill="none"
              stroke={COLOR.textFaint}
              strokeWidth={2}
            />
          </svg>

          {/* 测试 */}
          <div
            style={{
              position: 'absolute',
              left: 140,
              top: 160,
              padding: '12px 26px',
              borderRadius: 10,
              border: `2px solid ${pickTest > 0.4 ? COLOR.accentGreen : COLOR.border}`,
              background: pickTest > 0.4 ? `${COLOR.accentGreen}1F` : COLOR.panel,
              color: pickTest > 0.4 ? COLOR.accentGreen : COLOR.textDim,
              fontSize: 22,
              fontWeight: 600,
              transform: `scale(${1 + pickTest * 0.06})`,
            }}
          >
            进测试
          </div>

          {/* 沟通 */}
          <div
            style={{
              position: 'absolute',
              left: 400,
              top: 250,
              padding: '12px 26px',
              borderRadius: 10,
              border: `2px solid ${COLOR.border}`,
              background: COLOR.panel,
              color: COLOR.textFaint,
              fontSize: 22,
              opacity: 1 - otherFade * 0.85,
            }}
          >
            继续沟通
          </div>

          {/* AI 伸手 */}
          <div
            style={{
              position: 'absolute',
              left: 20,
              top: 20,
              opacity: aiReach * (1 - held),
              fontSize: 30,
              transform: `translate(${aiReach * 60}px, ${aiReach * 50}px)`,
            }}
          >
            🤖
          </div>
          {/* 手按住 */}
          {held > 0 ? (
            <div
              style={{
                position: 'absolute',
                left: 60,
                top: 56,
                opacity: held,
                fontSize: 34,
                transform: `scale(${1.3 - held * 0.3})`,
              }}
            >
              ✋
            </div>
          ) : null}
          {held > 0.5 ? (
            <div
              style={{
                position: 'absolute',
                left: 108,
                top: 90,
                opacity: held,
                fontFamily: FONT.mono,
                fontSize: 14,
                color: COLOR.accentWarm,
                whiteSpace: 'nowrap',
              }}
            >
              模型决策慢，且容易错
            </div>
          ) : null}

          {/* 光标 */}
          {frame > 278 && frame < 300 ? (
            <div
              style={{
                position: 'absolute',
                left: 110 + (frame - 278) * 3,
                top: 130 + (frame - 278) * 2.5,
                fontSize: 26,
                transform: 'rotate(-20deg)',
              }}
            >
              👆
            </div>
          ) : null}
        </div>

        <div
          style={{
            fontSize: 19,
            color: COLOR.textDim,
            opacity: interpolate(frame, [322, 344], [0, 1], {
              extrapolateLeft: 'clamp',
              extrapolateRight: 'clamp',
            }),
            lineHeight: 1.7,
          }}
        >
          你了解情况，所以决策只在一念之间。
          <br />
          模型只负责在<span style={{color: COLOR.accentGreen}}>被选中的场景</span>里干活。
        </div>
      </div>
    </AbsoluteFill>
  );
};
