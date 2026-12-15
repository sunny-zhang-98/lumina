// 视觉原语：全片复用的形状与积木。
// 原则：只画「真实的东西」—— 消息就是气泡，工具就是卡片，策略就是阀门。
// 颜色全部取自 theme.ts。

import React from 'react';
import {interpolate, useCurrentFrame} from 'remotion';
import {COLOR, EASE, FONT, NODE_COLOR, SIZE} from '../theme';

/** 0 → 1 进度 */
export const useProgress = (delay = 0, duration = 20) => {
  const frame = useCurrentFrame();
  return interpolate(frame - delay, [0, duration], [0, 1], {
    extrapolateLeft: 'clamp',
    extrapolateRight: 'clamp',
    easing: EASE.out,
  });
};

/** 打字机 */
export const useTypewriter = (text: string, progress: number) =>
  text.slice(0, Math.floor(text.length * progress));

// ── 消息气泡 ────────────────────────────────────────────────────────────

export const Bubble: React.FC<{
  role: 'user' | 'assistant';
  children: React.ReactNode;
  width?: number | string;
  dim?: boolean;
  style?: React.CSSProperties;
}> = ({role, children, width = 560, dim, style}) => {
  const isUser = role === 'user';
  return (
    <div
      style={{
        width,
        alignSelf: isUser ? 'flex-end' : 'flex-start',
        background: isUser ? COLOR.bubbleUser : COLOR.bubbleAI,
        border: `1px solid ${isUser ? COLOR.bubbleUserBorder : COLOR.bubbleAIBorder}`,
        borderRadius: 14,
        padding: '16px 20px',
        fontFamily: FONT.family,
        fontSize: SIZE.text,
        color: COLOR.text,
        lineHeight: 1.6,
        opacity: dim ? 0.28 : 1,
        transition: 'none',
        ...style,
      }}
    >
      {children}
    </div>
  );
};

/** 消息里的角色标签 */
export const RoleTag: React.FC<{children: React.ReactNode; color: string}> = ({
  children,
  color,
}) => (
  <div
    style={{
      fontFamily: FONT.mono,
      fontSize: 16,
      letterSpacing: 1,
      color,
      opacity: 0.8,
      marginBottom: 7,
    }}
  >
    {children}
  </div>
);

// ── 工具卡片 ────────────────────────────────────────────────────────────

export const ToolChip: React.FC<{
  name: string;
  active?: boolean;
  dim?: boolean;
  color?: string;
  style?: React.CSSProperties;
}> = ({name, active, dim, color = COLOR.accent, style}) => (
  <div
    style={{
      fontFamily: FONT.mono,
      fontSize: 21,
      padding: '8px 16px',
      borderRadius: 8,
      border: `1px solid ${active ? color : COLOR.border}`,
      background: active ? `${color}1F` : COLOR.panel,
      color: active ? color : dim ? COLOR.textFaint : COLOR.textDim,
      whiteSpace: 'nowrap',
      opacity: dim ? 0.45 : 1,
      ...style,
    }}
  >
    {name}
  </div>
);

// ── 开关：放行策略的最小可见单位 ─────────────────────────────────────────

export const Switch: React.FC<{on: number; color?: string}> = ({
  on,
  color = COLOR.accent,
}) => (
  <div
    style={{
      width: 46,
      height: 24,
      borderRadius: 12,
      background: on > 0.5 ? `${color}55` : COLOR.switchOff,
      border: `1px solid ${on > 0.5 ? color : COLOR.switchOffBorder}`,
      position: 'relative',
    }}
  >
    <div
      style={{
        position: 'absolute',
        top: 2,
        left: 2 + on * 22,
        width: 18,
        height: 18,
        borderRadius: 9,
        background: on > 0.5 ? color : COLOR.textFaint,
      }}
    />
  </div>
);

// ── 指令节点：SOP 里「发一条指令跑一轮」的方块 ───────────────────────────

export const CmdBlock: React.FC<{
  label: string;
  sub?: string;
  color?: string;
  progress?: number;
  width?: number;
}> = ({label, sub, color = NODE_COLOR.instruction, progress = 1, width = 300}) => (
  <div
    style={{
      width,
      padding: '14px 18px',
      borderRadius: 10,
      border: `1px solid ${color}`,
      background: `${color}14`,
      fontFamily: FONT.family,
      opacity: 0.35 + progress * 0.65,
    }}
  >
    <div style={{fontSize: 24, color: COLOR.text, fontWeight: 600}}>{label}</div>
    {sub ? (
      <div style={{fontSize: 17, color: COLOR.textDim, marginTop: 5}}>{sub}</div>
    ) : null}
  </div>
);

// ── 画面标题 ────────────────────────────────────────────────────────────

export const SceneTitle: React.FC<{
  kicker?: string;
  children: React.ReactNode;
  left?: boolean;
}> = ({kicker, children, left}) => (
  <div style={{textAlign: left ? 'left' : 'center'}}>
    {kicker ? (
      <div
        style={{
          fontFamily: FONT.mono,
          fontSize: 18,
          letterSpacing: 4,
          color: COLOR.accent,
          marginBottom: 12,
          opacity: 0.85,
        }}
      >
        {kicker}
      </div>
    ) : null}
    <div style={{fontSize: SIZE.h2, fontWeight: 700, color: COLOR.text}}>
      {children}
    </div>
  </div>
);

/** 底部一句话点题 */
export const Punch: React.FC<{children: React.ReactNode; progress: number}> = ({
  children,
  progress,
}) => (
  <div
    style={{
      fontFamily: FONT.family,
      fontSize: SIZE.body,
      color: COLOR.text,
      opacity: progress,
      transform: `translateY(${(1 - progress) * 12}px)`,
      textAlign: 'center',
    }}
  >
    {children}
  </div>
);
