import {COLOR, FONT, SIZE} from '../theme';

/** 把设计常量注入成 CSS 变量，供 ContextCompare.css 使用 */
export const ctxVars = {
  '--ctx-bg': COLOR.bg,
  '--ctx-bg-soft': COLOR.bgSoft,
  '--ctx-panel': COLOR.panel,
  '--ctx-surface-2': COLOR.surface2,
  '--ctx-border': COLOR.border,
  '--ctx-text': COLOR.text,
  '--ctx-text-dim': COLOR.textDim,
  '--ctx-text-faint': COLOR.textFaint,
  '--ctx-accent': COLOR.accent,
  '--ctx-accent-warm': COLOR.accentWarm,
  '--ctx-red': COLOR.accentRed,
  '--ctx-green': COLOR.accentGreen,
  '--ctx-purple': COLOR.accentPurple,
  '--ctx-edges': COLOR.textFaint,
  '--ctx-mono': FONT.mono,
  '--ctx-size-tiny': `${SIZE.tiny}px`,
  // 气泡
  '--ctx-bubble-user': COLOR.bubbleUser,
  '--ctx-bubble-user-border': COLOR.bubbleUserBorder,
  '--ctx-bubble-assistant': COLOR.bubbleAI,
  // 动作按钮
  '--ctx-chip-bg': COLOR.chipBg,
  '--ctx-chip-bg-hover': 'color-mix(in srgb, var(--ctx-mark) 11%, transparent)',
  '--ctx-chip-bg-active': 'color-mix(in srgb, var(--ctx-mark) 18%, transparent)',
  '--ctx-chip-glow': 'color-mix(in srgb, var(--ctx-mark) 33%, transparent)',
  // 开关 / 遮罩 / 投影
  '--ctx-switch-off': COLOR.switchOff,
  '--ctx-mask': COLOR.mask,
  '--ctx-shadow': COLOR.shadow,
  '--ctx-shadow-strong': COLOR.shadowStrong,
} as React.CSSProperties;

// ---------------------------------------------------------------- 两套尺度

/**
 * 只调这里的数字，组件和 CSS 都不用动。
 *
 *   solo    —— 导航关：消息独占画面，正文 42px（给手机看的放大版）
 *   withNav —— 导航开：消息缩到 28px、导航放大到 24px，两边落在同一档
 *
 * msgZoom 是消息列的等比缩放（正文 42 × msgZoom）；navFont 是 NavPanel.css
 * 里 1em 的值，面板宽度 navWidth 各自独立给。
 */
export type ScaleSet = {
  /** 消息列整体缩放，1 = 正文 42px */
  msgZoom: number;
  /** 消息列宽度（px，缩放前） */
  msgWidth: number;
  /** 导航字号基准（px），即 NavPanel.css 的 1em */
  navFont: number;
  /** 导航面板宽度（px） */
  navWidth: number;
};

export const SCALES: Record<'solo' | 'withNav' | 'withInput', ScaleSet> = {
  // 导航关：消息放大，导航不存在
  solo: {msgZoom: 1, msgWidth: 1600, navFont: 14, navWidth: 320},
  // 导航开：42 × 0.667 ≈ 28px，导航 24px
  withNav: {msgZoom: 0.667, msgWidth: 1600, navFont: 24, navWidth: 520},
  // 输入区一展开，底下多出两层，整屏再收一档
  withInput: {msgZoom: 0.56, msgWidth: 1600, navFont: 20, navWidth: 440},
};

const clamp01 = (p: number) => (p < 0 ? 0 : p > 1 ? 1 : p);

const mix = (a: ScaleSet, b: ScaleSet, k: number): ScaleSet => ({
  msgZoom: a.msgZoom + (b.msgZoom - a.msgZoom) * k,
  msgWidth: a.msgWidth + (b.msgWidth - a.msgWidth) * k,
  navFont: a.navFont + (b.navFont - a.navFont) * k,
  navWidth: a.navWidth + (b.navWidth - a.navWidth) * k,
});

/**
 * 三段尺度：solo →(p)→ withNav →(q)→ withInput。
 * p = 导航开没开；q = 输入区展开到哪。q 缺省 0，就是原来的两段。
 */
export const lerpScale = (p: number, q = 0): ScaleSet =>
  mix(mix(SCALES.solo, SCALES.withNav, clamp01(p)), SCALES.withInput, clamp01(q));
