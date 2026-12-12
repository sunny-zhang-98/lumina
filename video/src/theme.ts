// 全片设计常量：改这里，整片跟着变。

import {Easing} from 'remotion';

export const FPS = 30;
export const WIDTH = 1920;
export const HEIGHT = 1080;

export const COLOR = {
  // 底色：深色，贴近终端观感
  bg: '#0B0D12',
  bgSoft: '#12151D',
  panel: '#171B26',
  border: '#262C3A',
  // 前景
  text: '#E8EAF0',
  textDim: '#8A93A6',
  textFaint: '#5A6376',
  // 强调色
  accent: '#5B9DFF',
  accentWarm: '#FFB35B',
  accentGreen: '#3ECF8E',
  accentRed: '#FF6B6B',
  accentPurple: '#B47BFF',
} as const;

// SOP 六节点的配色
export const NODE_COLOR = {
  user: COLOR.accentWarm, // 用户对话：停住等人
  scene: COLOR.accent, // 场景
  mode: COLOR.accentPurple, // 模式切换
  instruction: COLOR.accentGreen, // 指令
  tool: COLOR.accentRed, // 工具
  cleanup: COLOR.textDim, // 清理
} as const;

export const FONT = {
  // 中文字体统一走 public/fonts 本地加载，见 fonts.ts
  family: '"Source Han Sans SC", "PingFang SC", "Noto Sans SC", sans-serif',
  mono: '"JetBrains Mono", "SF Mono", Menlo, monospace',
} as const;

// 字号档位：1920×1080 下观众距离较远，整体比网页大一档
export const SIZE = {
  h1: 104,
  h2: 72,
  h3: 52,
  body: 36, // 主要说明文字
  text: 26, // 正文/气泡里的字
  small: 22, // 次要说明
  tiny: 18, // 标签、meta
} as const;

export const SPACE = {
  page: 120, // 页面安全边距
  gap: 32,
} as const;

// 常用缓动：直接给 interpolate 用
export const EASE = {
  out: Easing.bezier(0.16, 1, 0.3, 1),
  inOut: Easing.bezier(0.65, 0, 0.35, 1),
} as const;
