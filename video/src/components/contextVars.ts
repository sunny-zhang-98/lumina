import {COLOR, FONT, SIZE} from '../theme';

/** 把设计常量注入成 CSS 变量，供 ContextCompare.css 使用 */
export const ctxVars = {
  '--ctx-bg-soft': COLOR.bgSoft,
  '--ctx-panel': COLOR.panel,
  '--ctx-border': COLOR.border,
  '--ctx-text': COLOR.text,
  '--ctx-text-dim': COLOR.textDim,
  '--ctx-text-faint': COLOR.textFaint,
  '--ctx-accent': COLOR.accent,
  '--ctx-accent-warm': COLOR.accentWarm,
  '--ctx-red': COLOR.accentRed,
  '--ctx-green': COLOR.accentGreen,
  '--ctx-mono': FONT.mono,
  '--ctx-size-tiny': `${SIZE.tiny}px`,
  // 气泡
  '--ctx-bubble-user': '#1D2433',
  '--ctx-bubble-user-border': '#2C3850',
  '--ctx-bubble-assistant': '#141821',
  // 动作按钮
  '--ctx-chip-bg': '#1A1E28',
  '--ctx-chip-bg-hover': 'color-mix(in srgb, var(--ctx-mark) 11%, transparent)',
  '--ctx-chip-bg-active': 'color-mix(in srgb, var(--ctx-mark) 18%, transparent)',
  '--ctx-chip-glow': 'color-mix(in srgb, var(--ctx-mark) 33%, transparent)',
} as React.CSSProperties;
