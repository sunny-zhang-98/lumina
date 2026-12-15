// 全片设计常量：改这里，整片跟着变。
//
// 规则：颜色只从本文件出，任何组件 / CSS 里都不写裸色值。
// 需要新颜色就在下面加一个语义名，不要在别处写字面量。

import {Easing} from 'remotion';

export const FPS = 30;
export const WIDTH = 1920;
export const HEIGHT = 1080;

export const COLOR = {
  // 底色：浅色纸面（原先的深色 #0B0D12）
  // 必须明显暗于 bgSoft/panel —— 卡片是「白纸压在灰桌上」。
  // 深色版靠 #0B0D12 → #15181F 的亮度差分出层次；
  // 上一版把 bg 设成 #F7F8FB，和 #FFFFFF 只差 4 个色阶，
  // 满屏卡片边界全消失（弹窗看着像「没有背景」）。
  bg: '#E8ECF3',
  bgSoft: '#FFFFFF',
  // 面板：白纸
  panel: '#FFFFFF',
  border: '#D8DFEA',
  // 次级面板：代码窗、窗口标题栏、编辑器底色
  surface2: '#F1F4F9',
  // 前景
  text: '#1A1F2E',
  textDim: '#5C6679',
  textFaint: '#98A1B2',
  // 强调色：浅底上整体压暗一档，否则发飘
  accent: '#3B57A8',
  accentWarm: '#C97A1C',
  accentGreen: '#1E9E6A',
  accentRed: '#D63535',
  accentPurple: '#7C4DD6',
  // 气泡
  bubbleUser: '#E9EEF8',
  bubbleUserBorder: '#C6D4EC',
  bubbleAI: '#FFFFFF',
  bubbleAIBorder: '#E3E7EF',
  // 芯片 / 徽标 / 标签底
  chipBg: '#F1F4F9',
  // 开关关闭态
  switchOff: '#D8DEE9',
  switchOffBorder: '#C3CBD9',
  // 遮罩：浅底上 0.42 压不住，提到 0.62（深底时 0.42 是够的）
  mask: 'rgba(26, 31, 46, 0.62)',
  // 投影：浅底上卡片靠这层浮起来，太重会像黑块
  shadow: 'rgba(26, 31, 46, 0.14)',
  shadowStrong: 'rgba(26, 31, 46, 0.26)',
  // 面板浮起的边：比 border 深一档的轮廓
  borderStrong: '#C2CBDA',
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

// 流图六种节点类型（FlowGraph 的徽标 + 左边框）
export const NODE_TYPE = {
  user_talk: {color: COLOR.accent, label: '用户对话'},
  send_command: {color: COLOR.accentGreen, label: '发指令'},
  tool_call: {color: '#0E8A7A', label: '调工具'},
  switch_mode: {color: COLOR.accentPurple, label: '切模式'},
  scene: {color: '#12897F', label: '场景分隔'},
  prune: {color: COLOR.accentRed, label: '清理消息'},
} as const;

// CSS 变量注入用：主题色板（ContextCompare / NavPanel / ChatInput 等共用）
export const CSS_VARS = {
  bg: COLOR.bg,
  'bg-soft': COLOR.bgSoft,
  panel: COLOR.panel,
  'surface-2': COLOR.surface2,
  border: COLOR.border,
  'border-strong': COLOR.borderStrong,
  text: COLOR.text,
  'text-dim': COLOR.textDim,
  'text-faint': COLOR.textFaint,
  accent: COLOR.accent,
  'accent-warm': COLOR.accentWarm,
  red: COLOR.accentRed,
  green: COLOR.accentGreen,
  purple: COLOR.accentPurple,
  'bubble-user': COLOR.bubbleUser,
  'bubble-user-border': COLOR.bubbleUserBorder,
  'bubble-assistant': COLOR.bubbleAI,
  'chip-bg': COLOR.chipBg,
  mask: COLOR.mask,
  shadow: COLOR.shadow,
  'shadow-strong': COLOR.shadowStrong,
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
  text: 26, // 正文/气泡里的文字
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
