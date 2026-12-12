import React from 'react';
import {AbsoluteFill, interpolate, useCurrentFrame} from 'remotion';
import {COLOR, EASE, FONT, SIZE} from '../theme';

// 05 SOP 六节点
// 装置：横向节点图
// 动作：节点逐个落地 → 连线描出 → 用户节点脉冲（停住等人）→ 推近看分支 → 回拉加环并剪断

const NODES = [
  {kind: 'user_talk', label: '用户对话', note: '停住，等你选', color: COLOR.accentWarm, x: 40},
  {kind: 'scene', label: '场景', note: '开新段落，不动权限', color: COLOR.accent, x: 310},
  {kind: 'switch_mode', label: '模式切换', note: '换工具包与放行策略', color: COLOR.accentPurple, x: 580},
  {kind: 'send_command', label: '指令', note: '按提示词跑一轮', color: COLOR.accentGreen, x: 850},
  {kind: 'tool_call', label: '工具', note: '直接执行，不花 token', color: COLOR.accentRed, x: 1120},
  {kind: 'prune', label: '清理', note: '只标不删', color: COLOR.textDim, x: 1390},
];

const CARD_W = 230;
const CARD_H = 130;
const ROW_Y = 330;

export const SopFlow: React.FC = () => {
  const frame = useCurrentFrame();

  const landP = (i: number) =>
    interpolate(frame, [6 + i * 12, 6 + i * 12 + 16], [0, 1], {
      extrapolateLeft: 'clamp',
      extrapolateRight: 'clamp',
      easing: EASE.out,
    });

  // 连线：节点落地后开始描
  const edgeP = (i: number) =>
    interpolate(frame, [80 + i * 14, 98 + i * 14], [0, 1], {
      extrapolateLeft: 'clamp',
      extrapolateRight: 'clamp',
      easing: EASE.inOut,
    });

  // 用户节点脉冲
  const pulse = (Math.sin(frame / 9) + 1) / 2;
  const pulseOn = frame > 150 && frame < 210;

  // 推近
  const zoom = interpolate(frame, [210, 236], [0, 1], {
    extrapolateLeft: 'clamp',
    extrapolateRight: 'clamp',
    easing: EASE.inOut,
  });
  // 回拉
  const back = interpolate(frame, [296, 320], [0, 1], {
    extrapolateLeft: 'clamp',
    extrapolateRight: 'clamp',
    easing: EASE.inOut,
  });
  const view = zoom - back;

  // 三条分支
  const branches = ['摘要', '口语化', '说清怎么改'];
  const branchP = (i: number) =>
    interpolate(frame, [236 + i * 10, 252 + i * 10], [0, 1], {
      extrapolateLeft: 'clamp',
      extrapolateRight: 'clamp',
      easing: EASE.out,
    });

  // 环 + 剪断
  const ringP = interpolate(frame, [330, 352], [0, 1], {
    extrapolateLeft: 'clamp',
    extrapolateRight: 'clamp',
    easing: EASE.out,
  });
  const cutP = interpolate(frame, [356, 374], [0, 1], {
    extrapolateLeft: 'clamp',
    extrapolateRight: 'clamp',
    easing: EASE.inOut,
  });
  const noCycle = interpolate(frame, [378, 396], [0, 1], {
    extrapolateLeft: 'clamp',
    extrapolateRight: 'clamp',
    easing: EASE.out,
  });

  const scale = 1 + view * 0.55;
  const tx = view * 260;

  return (
    <AbsoluteFill
      style={{
        backgroundColor: COLOR.bg,
        fontFamily: FONT.family,
        overflow: 'hidden',
      }}
    >
      <div style={{position: 'absolute', left: 100, top: 62}}>
        <div
          style={{
            fontFamily: FONT.mono,
            fontSize: 16,
            letterSpacing: 4,
            color: COLOR.accent,
            marginBottom: 10,
            opacity: 1 - view,
          }}
        >
          04 · SOP
        </div>
        <div
          style={{
            fontSize: SIZE.h2,
            fontWeight: 700,
            color: COLOR.text,
            opacity: 1 - view,
          }}
        >
          一个流，六种节点
        </div>
      </div>

      <div
        style={{
          position: 'absolute',
          left: 0,
          top: 0,
          width: 1920,
          height: 1080,
          transform: `translateX(${-tx}px) scale(${scale})`,
          transformOrigin: '420px 400px',
        }}
      >
        {/* 连线 */}
        <svg
          width={1920}
          height={1080}
          style={{position: 'absolute', left: 0, top: 0}}
        >
          {NODES.slice(0, -1).map((n, i) => {
            const x1 = n.x + CARD_W;
            const x2 = NODES[i + 1].x;
            const p = edgeP(i);
            const y = ROW_Y + CARD_H / 2;
            return (
              <g key={i} opacity={(1 - view) * p}>
                <line
                  x1={x1}
                  y1={y}
                  x2={x1 + (x2 - x1) * p}
                  y2={y}
                  stroke={COLOR.textFaint}
                  strokeWidth={2}
                />
                {p > 0.9 ? (
                  <polygon
                    points={`${x2 - 9},${y - 5} ${x2},${y} ${x2 - 9},${y + 5}`}
                    fill={COLOR.textFaint}
                  />
                ) : null}
              </g>
            );
          })}

          {/* 用户节点的三条分支 */}
          {branches.map((b, i) => {
            const p = branchP(i);
            if (view < 0.5) return null;
            const startX = NODES[0].x + CARD_W;
            const startY = ROW_Y + CARD_H / 2;
            const endX = startX + 260;
            const endY = ROW_Y - 40 + i * 90;
            const midX = startX + 130;
            return (
              <path
                key={b}
                d={`M ${startX} ${startY} C ${midX} ${startY}, ${midX} ${endY}, ${endX} ${endY}`}
                fill="none"
                stroke={COLOR.accentWarm}
                strokeWidth={2}
                pathLength={1}
                strokeDasharray="1 0"
                strokeDashoffset={1 - p}
                opacity={view * p}
              />
            );
          })}
        </svg>

        {/* 分支按钮文字 */}
        {branches.map((b, i) => {
          const p = branchP(i);
          if (view < 0.5) return null;
          const startX = NODES[0].x + CARD_W;
          const endX = startX + 280;
          const endY = ROW_Y - 40 + i * 90;
          return (
            <div
              key={b}
              style={{
                position: 'absolute',
                left: endX,
                top: endY - 16,
                padding: '6px 16px',
                borderRadius: 8,
                background: `${COLOR.accentWarm}1F`,
                border: `1px solid ${COLOR.accentWarm}77`,
                color: COLOR.accentWarm,
                fontSize: 19,
                opacity: view * p,
                transform: `translateX(${(1 - p) * -14}px)`,
              }}
            >
              {b}
            </div>
          );
        })}

        {/* 节点卡片 */}
        {NODES.map((n, i) => {
          const p = landP(i);
          const isUser = n.kind === 'user_talk';
          const glow = isUser && pulseOn ? 0.45 + pulse * 0.55 : 0;
          return (
            <div
              key={n.kind}
              style={{
                position: 'absolute',
                left: n.x,
                top: ROW_Y,
                width: CARD_W,
                height: CARD_H,
                borderRadius: 14,
                border: `2px solid ${p > 0.5 ? n.color : COLOR.border}`,
                background: '#141821',
                boxShadow: `0 0 ${glow * 46}px ${n.color}${Math.round(glow * 140)
                  .toString(16)
                  .padStart(2, '0')}, 0 0 0 ${glow * 6}px ${n.color}22`,
                opacity: p * (isUser && view > 0.6 ? 1 : 1),
                transform: `scale(${0.9 + p * 0.1})`,
                padding: '16px 18px',
                display: 'flex',
                flexDirection: 'column',
                justifyContent: 'center',
              }}
            >
              <div
                style={{
                  fontFamily: FONT.mono,
                  fontSize: 12,
                  letterSpacing: 1,
                  color: n.color,
                  marginBottom: 6,
                  opacity: 0.9,
                }}
              >
                {n.kind}
              </div>
              <div style={{fontSize: 26, fontWeight: 700, color: COLOR.text}}>{n.label}</div>
              <div style={{fontSize: 14, color: COLOR.textFaint, marginTop: 6}}>{n.note}</div>
            </div>
          );
        })}

        {/* 用户节点的手：停住 */}
        {pulseOn ? (
          <div
            style={{
              position: 'absolute',
              left: NODES[0].x + CARD_W / 2,
              top: ROW_Y + CARD_H + 24,
              transform: 'translateX(-50%)',
              opacity: interpolate(frame, [150, 168], [0, 1], {
                extrapolateLeft: 'clamp',
                extrapolateRight: 'clamp',
              }),
              textAlign: 'center',
            }}
          >
            <div style={{fontSize: 34}}>✋</div>
            <div
              style={{
                fontSize: 14,
                color: COLOR.accentWarm,
                fontFamily: FONT.mono,
                marginTop: 4,
                whiteSpace: 'nowrap',
              }}
            >
              这里停住，等你
            </div>
          </div>
        ) : null}

        {/* 无环：红色环 + 剪断 */}
        {ringP > 0 ? (
          <svg
            width={1920}
            height={1080}
            style={{position: 'absolute', left: 0, top: 0, pointerEvents: 'none'}}
          >
            <path
              d={`M ${NODES[0].x + CARD_W / 2} ${ROW_Y - 40}
                  L ${NODES[5].x + CARD_W / 2} ${ROW_Y - 40}
                  L ${NODES[5].x + CARD_W / 2} ${ROW_Y + CARD_H + 60}
                  L ${NODES[0].x + CARD_W / 2} ${ROW_Y + CARD_H + 60}
                  Z`}
              fill="none"
              stroke={COLOR.accentRed}
              strokeWidth={2}
              strokeDasharray="10 8"
              pathLength={1}
              strokeDashoffset={1 - ringP + cutP * 0.5}
              opacity={ringP * (1 - cutP * 0.85)}
            />
            {/* 剪刀位置 */}
            {cutP > 0 && cutP < 1 ? (
              <text
                x={NODES[2].x + CARD_W / 2}
                y={ROW_Y - 26}
                fontSize={26}
                opacity={1 - Math.abs(cutP - 0.5) * 2}
              >
                ✂️
              </text>
            ) : null}
          </svg>
        ) : null}
      </div>

      {/* 无环结论 */}
      <div
        style={{
          position: 'absolute',
          bottom: 90,
          width: '100%',
          textAlign: 'center',
          opacity: noCycle,
          fontFamily: FONT.mono,
          fontSize: 20,
          color: COLOR.accentGreen,
          letterSpacing: 2,
        }}
      >
        加载期校验：无环 · 连线指向存在的节点 · 模式必须先定义
      </div>
    </AbsoluteFill>
  );
};
