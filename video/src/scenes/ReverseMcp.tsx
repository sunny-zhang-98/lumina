import React from 'react';
import {AbsoluteFill, interpolate, useCurrentFrame} from 'remotion';
import {COLOR, EASE, FONT, SIZE} from '../theme';

// 08 反向注册（不是 MCP）
// 上下两行箭头对比 + WebSocket 波浪线 + 穿墙（NAT）
// 后面接：工具 vs 状态 的分野

const STEPS = ['hello', 'register', 'invoke', 'state.get'];

export const ReverseMcp: React.FC = () => {
  const frame = useCurrentFrame();

  const headIn = interpolate(frame, [0, 18], [0, 1], {
    extrapolateLeft: 'clamp',
    extrapolateRight: 'clamp',
    easing: EASE.out,
  });

  const mcpIn = interpolate(frame, [16, 40], [0, 1], {
    extrapolateLeft: 'clamp',
    extrapolateRight: 'clamp',
    easing: EASE.out,
  });

  // 下半：整体翻转
  const flip = interpolate(frame, [70, 104], [0, 1], {
    extrapolateLeft: 'clamp',
    extrapolateRight: 'clamp',
    easing: EASE.inOut,
  });

  // 穿墙
  const wallIn = interpolate(frame, [110, 128], [0, 1], {
    extrapolateLeft: 'clamp',
    extrapolateRight: 'clamp',
    easing: EASE.out,
  });

  // 四个消息气泡依次传
  const msgP = (i: number) =>
    interpolate(frame, [136 + i * 18, 154 + i * 18], [0, 1], {
      extrapolateLeft: 'clamp',
      extrapolateRight: 'clamp',
      easing: EASE.out,
    });

  // 状态对比
  const stateIn = interpolate(frame, [230, 254], [0, 1], {
    extrapolateLeft: 'clamp',
    extrapolateRight: 'clamp',
    easing: EASE.out,
  });
  const loopP = interpolate(frame, [266, 300], [0, 1], {
    extrapolateLeft: 'clamp',
    extrapolateRight: 'clamp',
    easing: EASE.inOut,
  });

  return (
    <AbsoluteFill
      style={{
        backgroundColor: COLOR.bg,
        fontFamily: FONT.family,
        padding: '54px 90px',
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
          08 · 插件
        </div>
        <div style={{fontSize: SIZE.h3, fontWeight: 700, color: COLOR.text}}>
          方向反过来：不是 MCP，是插件主动注册
        </div>
      </div>

      {/* 上半：MCP */}
      <div style={{marginTop: 24, opacity: mcpIn}}>
        <div
          style={{
            display: 'flex',
            alignItems: 'center',
            gap: 24,
            height: 74,
            padding: '0 24px',
            borderRadius: 12,
            border: `1px solid ${COLOR.border}`,
            background: '#0F131B',
          }}
        >
          <div
            style={{
              fontFamily: FONT.mono,
              fontSize: 13,
              color: COLOR.textFaint,
              width: 150,
            }}
          >
            MCP · 传统
          </div>
          <div style={{fontSize: 20, color: COLOR.textDim}}>Agent</div>
          <div style={{flex: 1, position: 'relative', height: 20}}>
            <svg width="100%" height={20} preserveAspectRatio="none">
              <line x1={0} y1={10} x2="100%" y2={10} stroke={COLOR.textFaint} strokeWidth={2} />
              <polygon
                points="calc(100% - 10px),5 100%,10 calc(100% - 10px),15"
                fill={COLOR.textFaint}
              />
            </svg>
          </div>
          <div style={{fontSize: 20, color: COLOR.textDim}}>Service</div>
          <div style={{fontSize: 13, color: COLOR.textFaint, width: 300}}>
            要求服务端可被访问 + 改造权限
          </div>
        </div>
      </div>

      {/* 下半：Lumina，方向翻转 */}
      <div
        style={{
          marginTop: 16,
          opacity: flip,
          transform: `scaleY(${flip < 1 ? 1 - (1 - flip) * 0.15 : 1})`,
        }}
      >
        <div
          style={{
            display: 'flex',
            alignItems: 'center',
            gap: 24,
            height: 96,
            padding: '0 24px',
            borderRadius: 12,
            border: `1.5px solid ${COLOR.accent}`,
            background: `${COLOR.accent}0F`,
            boxShadow: `0 0 40px ${COLOR.accent}22`,
          }}
        >
          <div
            style={{
              fontFamily: FONT.mono,
              fontSize: 13,
              color: COLOR.accent,
              width: 150,
            }}
          >
            Lumina · 反向
          </div>

          {/* 插件侧 */}
          <div style={{fontSize: 20, color: COLOR.accentWarm, whiteSpace: 'nowrap'}}>
            工具 / 前端页面
          </div>

          {/* WebSocket 波浪线 */}
          <div style={{flex: 1, position: 'relative', height: 60}}>
            <svg width="100%" height={60} preserveAspectRatio="none">
              <path
                d="M 0 30 Q 30 8, 60 30 T 120 30 T 180 30 T 240 30 T 300 30 T 360 30 T 420 30"
                fill="none"
                stroke={COLOR.accent}
                strokeWidth={2}
                opacity={0.8}
              />
              <circle r={4} fill={COLOR.accent}>
                <animateMotion dur="1.6s" repeatCount="indefinite" path="M 0 30 Q 30 8, 60 30 T 120 30 T 180 30 T 240 30 T 300 30 T 360 30 T 420 30" />
              </circle>
            </svg>
            {/* 四个消息气泡 */}
            {STEPS.map((s, i) => {
              const p = msgP(i);
              return (
                <div
                  key={s}
                  style={{
                    position: 'absolute',
                    left: `${14 + i * 20}%`,
                    top: 60 - p * 0 + (i % 2 ? 12 : -26),
                    fontFamily: FONT.mono,
                    fontSize: 13,
                    padding: '2px 8px',
                    borderRadius: 5,
                    background: `${COLOR.accent}22`,
                    border: `1px solid ${COLOR.accent}66`,
                    color: COLOR.accent,
                    opacity: p,
                    transform: `translateX(${(1 - p) * -20}px)`,
                    whiteSpace: 'nowrap',
                  }}
                >
                  {s}
                </div>
              );
            })}
          </div>

          <div style={{fontSize: 20, color: COLOR.text, whiteSpace: 'nowrap'}}>Agent</div>
        </div>

        {/* 穿墙说明 */}
        <div
          style={{
            display: 'flex',
            alignItems: 'center',
            gap: 18,
            marginTop: 14,
            opacity: wallIn,
          }}
        >
          {/* 墙 */}
          <div
            style={{
              width: 62,
              height: 54,
              borderRadius: 4,
              background:
                'repeating-linear-gradient(45deg, #2A3040 0 6px, #232936 6px 12px)',
              border: `1px solid ${COLOR.border}`,
              position: 'relative',
            }}
          >
            <div
              style={{
                position: 'absolute',
                left: 62,
                top: 24,
                width: 34,
                height: 2,
                background: COLOR.accentGreen,
                boxShadow: `0 0 14px ${COLOR.accentGreen}`,
              }}
            />
          </div>
          <div style={{fontSize: 16, color: COLOR.textDim, lineHeight: 1.6}}>
            插件只要<span style={{color: COLOR.accentGreen}}>能连出去</span>就行 ——
            躲在 NAT 后面、内网、浏览器标签页里都能用。
            <br />
            <span style={{color: COLOR.textFaint}}>
              连接一断，系统立刻知道；重连之后自动恢复。
            </span>
          </div>
        </div>
      </div>

      {/* 底部：工具 vs 状态 */}
      <div style={{marginTop: 18, opacity: stateIn}}>
        <div style={{height: 1, background: COLOR.border, marginBottom: 16}} />
        <div style={{display: 'flex', alignItems: 'stretch', gap: 40}}>
          {/* 工具 */}
          <div style={{width: 420}}>
            <div
              style={{
                fontFamily: FONT.mono,
                fontSize: 14,
                color: COLOR.accent,
                marginBottom: 8,
              }}
            >
              工具 = 动作
            </div>
            <div style={{fontSize: 16, color: COLOR.textDim, lineHeight: 1.6}}>
              LLM 决定调不调
              <br />
              结果<span style={{color: COLOR.text}}>进消息历史</span>，永久留存
            </div>
            <div
              style={{
                marginTop: 10,
                display: 'flex',
                alignItems: 'center',
                gap: 8,
                fontFamily: FONT.mono,
                fontSize: 12,
                color: COLOR.textFaint,
              }}
            >
              invoke → tool_result → DB
            </div>
          </div>

          <div style={{width: 1, background: COLOR.border}} />

          {/* 状态 */}
          <div style={{flex: 1, position: 'relative'}}>
            <div
              style={{
                fontFamily: FONT.mono,
                fontSize: 14,
                color: COLOR.accentGreen,
                marginBottom: 8,
              }}
            >
              状态 = 观察
            </div>
            <div style={{fontSize: 16, color: COLOR.textDim, lineHeight: 1.6}}>
              用户在面板上勾选
              <br />
              每轮 LLM 调用前拉一次，<span style={{color: COLOR.text}}>不留痕</span>
            </div>
            {/* 循环箭头 */}
            <svg
              width={300}
              height={70}
              style={{position: 'absolute', right: 0, top: 0, opacity: loopP}}
            >
              <path
                d="M 20 50 Q 150 -10, 280 50"
                fill="none"
                stroke={COLOR.accentGreen}
                strokeWidth={1.6}
                strokeDasharray="6 5"
                pathLength={1}
                strokeDashoffset={1 - loopP}
              />
              <polygon
                points="274,44 284,52 272,56"
                fill={COLOR.accentGreen}
                opacity={loopP}
              />
              <text x={88} y={14} fill={COLOR.accentGreen} fontSize={12} fontFamily={FONT.mono}>
                每轮刷新 · 不进历史
              </text>
            </svg>
          </div>
        </div>

        <div
          style={{
            marginTop: 14,
            textAlign: 'center',
            fontSize: 20,
            color: COLOR.text,
            opacity: loopP,
          }}
        >
          工具决定「能做什么」，状态决定「能看见什么」
        </div>
      </div>
    </AbsoluteFill>
  );
};
