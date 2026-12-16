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

// ── 浏览器外壳：红黄绿三点 + 标签页 + 地址栏 ──────────────────────────────
//
// 只画壳，不画内容。里面装什么由 children 给。
// 位置/宽度由调用方定（要么绝对定位，要么给个宽高）。

export const BrowserFrame: React.FC<{
  /** 标签页上的标题 */
  tabTitle: string;
  /** 标签页上的副标题（应用名） */
  tabApp?: string;
  /** 地址栏里的 URL */
  url: string;
  /** 顶栏的主色点（默认绿） */
  dotColor?: string;
  children: React.ReactNode;
  style?: React.CSSProperties;
}> = ({tabTitle, tabApp, url, dotColor = COLOR.accentGreen, children, style}) => (
  <div
    style={{
      display: 'flex',
      flexDirection: 'column',
      borderRadius: 12,
      border: `1.5px solid ${COLOR.border}`,
      background: COLOR.bgSoft,
      overflow: 'hidden',
      ...style,
    }}
  >
    {/* 外壳：三圆点 + 标签页 */}
    <div
      style={{
        flexShrink: 0,
        background: COLOR.surface2,
        borderBottom: `1px solid ${COLOR.border}`,
      }}
    >
      <div
        style={{
          height: 30,
          display: 'flex',
          alignItems: 'center',
          gap: 7,
          padding: '0 16px',
        }}
      >
        <span style={{width: 10, height: 10, borderRadius: 999, background: COLOR.accentRed}} />
        <span style={{width: 10, height: 10, borderRadius: 999, background: COLOR.accentWarm}} />
        <span style={{width: 10, height: 10, borderRadius: 999, background: COLOR.accentGreen}} />
      </div>

      <div style={{display: 'flex', alignItems: 'flex-end', gap: 4, padding: '0 12px'}}>
        <span
          style={{
            width: 16,
            height: 16,
            borderRadius: 5,
            border: `1px solid ${COLOR.border}`,
            color: COLOR.textFaint,
            fontSize: 13,
            display: 'flex',
            alignItems: 'center',
            justifyContent: 'center',
            margin: '0 2px 10px 0',
          }}
        >
          +
        </span>
        <div
          style={{
            display: 'flex',
            alignItems: 'center',
            gap: 10,
            height: 34,
            padding: '0 14px',
            borderRadius: '8px 8px 0 0',
            background: COLOR.bgSoft,
            border: `1px solid ${COLOR.border}`,
            borderBottom: 'none',
            fontSize: 16,
            color: COLOR.text,
          }}
        >
          <span style={{width: 8, height: 8, borderRadius: 999, background: dotColor}} />
          <span style={{fontWeight: 600}}>{tabTitle}</span>
          {tabApp ? (
            <span style={{color: COLOR.textFaint, fontSize: 15}}>{tabApp}</span>
          ) : null}
        </div>
      </div>
    </div>

    {/* 地址栏 */}
    <div
      style={{
        flexShrink: 0,
        height: 44,
        display: 'flex',
        alignItems: 'center',
        gap: 12,
        padding: '0 16px',
        borderBottom: `1px solid ${COLOR.border}`,
        background: COLOR.bgSoft,
      }}
    >
      <span style={{fontSize: 16, color: COLOR.textFaint}}>←</span>
      <span style={{fontSize: 16, color: COLOR.textFaint}}>→</span>
      <span style={{fontSize: 16, color: COLOR.textFaint}}>↻</span>
      <div
        style={{
          flex: 1,
          height: 28,
          display: 'flex',
          alignItems: 'center',
          borderRadius: 8,
          background: COLOR.panel,
          border: `1px solid ${COLOR.border}`,
          padding: '0 12px',
          fontFamily: FONT.mono,
          fontSize: 15,
          color: COLOR.textDim,
        }}
      >
        {url}
      </div>
    </div>

    {/* 内容 */}
    <div style={{flex: 1, minHeight: 0, display: 'flex', flexDirection: 'column'}}>
      {children}
    </div>
  </div>
);

// ── Lumina 面板外壳：紫点 + 「Lumina 上下文」顶栏 + 内容区 ────────────────
//
// 只画壳。内容由 children 给（聊天气泡、工具卡、模式列表……）。
// 尺寸/定位由调用方定。

export const LuminaFrame: React.FC<{
  children: React.ReactNode;
  style?: React.CSSProperties;
  /** 内容区的 padding，默认 '20px 22px' */
  padding?: string;
}> = ({children, style, padding = '20px 22px'}) => (
  <div
    style={{
      display: 'flex',
      flexDirection: 'column',
      borderRadius: 14,
      border: `1.5px solid ${COLOR.border}`,
      background: COLOR.bgSoft,
      overflow: 'hidden',
      ...style,
    }}
  >
    <div
      style={{
        height: 52,
        flexShrink: 0,
        display: 'flex',
        alignItems: 'center',
        gap: 12,
        padding: '0 22px',
        borderBottom: `1px solid ${COLOR.border}`,
        background: COLOR.surface2,
      }}
    >
      <span
        style={{width: 8, height: 8, borderRadius: 999, background: COLOR.accentPurple}}
      />
      <span style={{fontSize: 19, fontWeight: 600}}>Lumina</span>
      <span style={{fontSize: 15, color: COLOR.textFaint}}>上下文</span>
    </div>
    <div style={{flex: 1, minHeight: 0, padding, overflow: 'hidden'}}>{children}</div>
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
