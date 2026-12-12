import React from 'react';
import {AbsoluteFill, interpolate, useCurrentFrame} from 'remotion';
import {COLOR, EASE, FONT, SIZE} from '../theme';

// 10 审批与持久化
// 装置：时间轴 + SSE 流 + 预览。
// 三幕：
//   A 审批时流凝固（不超时）
//   B 进程重启（断电），流断成两截
//   C 从 DB 读回未处理的 tool_use，重新长出一条流
// 另外把「两阶段预览 + 基线已变」并进来

export const ApprovalPersist: React.FC = () => {
  const frame = useCurrentFrame();

  const headIn = interpolate(frame, [0, 18], [0, 1], {
    extrapolateLeft: 'clamp',
    extrapolateRight: 'clamp',
    easing: EASE.out,
  });

  // 幕 A：流推进到审批点
  const flowP = interpolate(frame, [16, 80], [0, 1], {
    extrapolateLeft: 'clamp',
    extrapolateRight: 'clamp',
    easing: EASE.out,
  });
  // 凝固
  const freezePulse = frame > 80 && frame < 130 ? (Math.sin(frame / 10) + 1) / 2 : 0;

  // 幕 B：重启
  const crash = interpolate(frame, [136, 152], [0, 1], {
    extrapolateLeft: 'clamp',
    extrapolateRight: 'clamp',
  });
  const dark = interpolate(frame, [150, 164], [0, 1], {
    extrapolateLeft: 'clamp',
    extrapolateRight: 'clamp',
  });
  const revive = interpolate(frame, [176, 216], [0, 1], {
    extrapolateLeft: 'clamp',
    extrapolateRight: 'clamp',
    easing: EASE.out,
  });

  // 幕 C：预览两阶段
  const previewIn = interpolate(frame, [236, 258], [0, 1], {
    extrapolateLeft: 'clamp',
    extrapolateRight: 'clamp',
    easing: EASE.out,
  });
  const baselineChanged = interpolate(frame, [286, 304], [0, 1], {
    extrapolateLeft: 'clamp',
    extrapolateRight: 'clamp',
    easing: EASE.inOut,
  });
  const rejected = interpolate(frame, [310, 328], [0, 1], {
    extrapolateLeft: 'clamp',
    extrapolateRight: 'clamp',
    easing: EASE.out,
  });

  const punch = interpolate(frame, [344, 368], [0, 1], {
    extrapolateLeft: 'clamp',
    extrapolateRight: 'clamp',
    easing: EASE.out,
  });

  const TY = 250;

  return (
    <AbsoluteFill
      style={{
        backgroundColor: COLOR.bg,
        fontFamily: FONT.family,
        padding: '50px 90px',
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
          10 · 审批
        </div>
        <div style={{fontSize: SIZE.h3, fontWeight: 700, color: COLOR.text}}>
          卡在审批上，也不怕断电
        </div>
      </div>

      {/* 时间轴 */}
      <div style={{position: 'relative', height: 300, marginTop: 24}}>
        {/* 底轴 */}
        <div
          style={{
            position: 'absolute',
            left: 0,
            top: TY,
            width: '100%',
            height: 2,
            background: COLOR.border,
          }}
        />

        {/* SSE 流 */}
        <div
          style={{
            position: 'absolute',
            left: 0,
            top: TY,
            height: 3,
            width: crash > 0.5 ? `${flowP * 62}%` : `${flowP * 62}%`,
            background: `linear-gradient(90deg, ${COLOR.accent}00, ${COLOR.accent})`,
            opacity: 1 - dark * 0.85,
          }}
        />

        {/* 流上的事件点 */}
        {[0.08, 0.2, 0.32, 0.44].map((p, i) => {
          const on = flowP > p;
          return (
            <div
              key={i}
              style={{
                position: 'absolute',
                left: `${p * 100}%`,
                top: TY - 5,
                width: 12,
                height: 12,
                borderRadius: 6,
                background: on ? COLOR.accent : COLOR.border,
                boxShadow: on ? `0 0 14px ${COLOR.accent}` : 'none',
              }}
            />
          );
        })}

        {/* 审批点 */}
        <div
          style={{
            position: 'absolute',
            left: '62%',
            top: TY - 14,
            width: 30,
            height: 30,
            borderRadius: 15,
            border: `2px solid ${COLOR.accentWarm}`,
            background: `${COLOR.accentWarm}22`,
            boxShadow: `0 0 ${20 + freezePulse * 40}px ${COLOR.accentWarm}${Math.round(
              40 + freezePulse * 120,
            )
              .toString(16)
              .padStart(2, '0')}`,
          }}
        />

        {/* 审批标签 */}
        <div
          style={{
            position: 'absolute',
            left: '62%',
            top: TY + 34,
            transform: 'translateX(-24px)',
            whiteSpace: 'nowrap',
            opacity: flowP > 0.6 ? 1 : 0,
          }}
        >
          <div
            style={{
              fontFamily: FONT.mono,
              fontSize: 14,
              color: COLOR.accentWarm,
              marginBottom: 4,
            }}
          >
            tool_approval_required
          </div>
          <div style={{fontSize: 15, color: COLOR.textDim}}>
            {frame < 176 ? '永久阻塞，不超时' : '刷新 / 重启后重新接上'}
          </div>
        </div>

        {/* 断电标记 */}
        {crash > 0 ? (
          <>
            <div
              style={{
                position: 'absolute',
                left: '62%',
                top: TY - 90,
                transform: 'translateX(-50%)',
                fontSize: 32,
                opacity: crash * (1 - revive * 0.6),
              }}
            >
              ⚡
            </div>
            <div
              style={{
                position: 'absolute',
                left: '62%',
                top: TY - 60,
                transform: 'translateX(-50%)',
                fontSize: 13,
                fontFamily: FONT.mono,
                color: COLOR.accentRed,
                opacity: crash * (1 - revive),
                whiteSpace: 'nowrap',
              }}
            >
              进程重启
            </div>
          </>
        ) : null}

        {/* 重启后重新长出的流 */}
        {revive > 0 ? (
          <>
            <div
              style={{
                position: 'absolute',
                left: '62%',
                top: TY,
                height: 3,
                width: `${revive * 28}%`,
                background: COLOR.accentGreen,
                boxShadow: `0 0 16px ${COLOR.accentGreen}`,
              }}
            />
            <div
              style={{
                position: 'absolute',
                left: '66%',
                top: TY - 58,
                fontFamily: FONT.mono,
                fontSize: 13,
                color: COLOR.accentGreen,
                opacity: revive,
                whiteSpace: 'nowrap',
              }}
            >
              从 DB 读回未处理的 tool_use，重新等待
            </div>
          </>
        ) : null}

        {/* 数据库 */}
        <div
          style={{
            position: 'absolute',
            left: 0,
            top: TY + 96,
            display: 'flex',
            alignItems: 'center',
            gap: 12,
            opacity: flowP,
          }}
        >
          <div
            style={{
              width: 44,
              height: 44,
              borderRadius: 8,
              border: `1.5px solid ${COLOR.accentGreen}88`,
              background: `${COLOR.accentGreen}14`,
              display: 'flex',
              alignItems: 'center',
              justifyContent: 'center',
              fontSize: 20,
            }}
          >
            🗄
          </div>
          <div style={{fontSize: 16, color: COLOR.textDim, lineHeight: 1.55}}>
            <span style={{color: COLOR.accentGreen}}>DB 是唯一状态源</span>
            <br />
            <span style={{fontSize: 14, color: COLOR.textFaint}}>
              没有内存 channel，没有超时
            </span>
          </div>
        </div>
      </div>

      {/* 预览两阶段 */}
      <div style={{opacity: previewIn, marginTop: 6}}>
        <div style={{height: 1, background: COLOR.border, marginBottom: 16}} />
        <div style={{display: 'flex', gap: 40, alignItems: 'flex-start'}}>
          <div style={{width: 420}}>
            <div
              style={{
                fontFamily: FONT.mono,
                fontSize: 14,
                color: COLOR.accentWarm,
                marginBottom: 8,
              }}
            >
              两阶段：先预览，再落盘
            </div>
            <div style={{fontSize: 16, color: COLOR.textDim, lineHeight: 1.65}}>
              preview 只算不写 → 你看 diff → 确认后 execute。
              <br />
              确认之前文件被别人改过？<span style={{color: COLOR.accentRed}}>报错，不盲写。</span>
            </div>
          </div>

          {/* diff 面板 */}
          <div
            style={{
              flex: 1,
              borderRadius: 10,
              border: `1px solid ${rejected > 0.5 ? COLOR.accentRed : COLOR.border}`,
              background: '#0F131B',
              padding: 14,
              position: 'relative',
              opacity: 1 - rejected * 0.4,
            }}
          >
            <div style={{fontFamily: FONT.mono, fontSize: 12, color: COLOR.textFaint}}>
              doc/sop.md
            </div>
            <div style={{fontFamily: FONT.mono, fontSize: 13, marginTop: 8, lineHeight: 1.7}}>
              <div style={{color: COLOR.accentRed, background: `${COLOR.accentRed}18`, padding: '1px 5px', borderRadius: 3}}>
                -  let prompt = role.system_prompt;
              </div>
              <div style={{color: COLOR.accentGreen, background: `${COLOR.accentGreen}18`, padding: '1px 5px', borderRadius: 3, marginTop: 2}}>
                +  let prompt = sop.prompt.layout;
              </div>
            </div>

            {/* 基线变了 */}
            {baselineChanged > 0 ? (
              <div
                style={{
                  position: 'absolute',
                  right: 12,
                  top: 10,
                  fontFamily: FONT.mono,
                  fontSize: 12,
                  color: COLOR.accentRed,
                  opacity: baselineChanged,
                  padding: '2px 8px',
                  borderRadius: 4,
                  background: `${COLOR.accentRed}1A`,
                  border: `1px solid ${COLOR.accentRed}66`,
                }}
              >
                基线已变
              </div>
            ) : null}

            {/* 拒绝提示 */}
            {rejected > 0 ? (
              <div
                style={{
                  marginTop: 10,
                  fontSize: 14,
                  color: COLOR.accentRed,
                  opacity: rejected,
                  lineHeight: 1.6,
                }}
              >
                ✕ 预览已失效：文件在你确认之前被改动过。为避免覆盖别人的修改，这次执行已中止。
              </div>
            ) : null}
          </div>
        </div>
      </div>

      <div
        style={{
          position: 'absolute',
          bottom: 46,
          width: '100%',
          left: 0,
          textAlign: 'center',
          opacity: punch,
          fontSize: 20,
          color: COLOR.textDim,
        }}
      >
        人在环里 —— 是设计本身，不是兜底方案
      </div>
    </AbsoluteFill>
  );
};
