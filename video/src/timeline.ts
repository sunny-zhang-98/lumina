// 章节时间轴：配音定稿后，用音频真实时长替换 seconds。
// 好处：Main 只读这一张表，章节改动不影响别处。

import {FPS} from './theme';
import {OPENING_TITLE_FRAMES} from './scenes/OpeningTitle';
import {OPENING_DEMO_FRAMES} from './scenes/OpeningDemo';
import {MODE_FLOW_DEMO_FRAMES} from './scenes/ModeFlowDemo';
import {TOOLSDK_DEMO_FRAMES} from './scenes/ToolSdkDemo';
import {LUAPACK_DEMO_FRAMES} from './scenes/LuaPackDemo';
import {VSCODE_DEMO_FRAMES} from './scenes/VSCodeDemo';
import {SOP_DEMO_FRAMES} from './scenes/SopDemo';
import {EXP_DEMO_FRAMES} from './scenes/ExperienceDemo';
import {COMPARE_DEMO_FRAMES} from './scenes/CompareDemo';
import {OUTRO_DEMO_FRAMES} from './scenes/OutroDemo';

/**
 * 每个章节的帧数，从各自场景导出的 *_FRAMES 来。
 *
 * ⚠️ 不能在 CHAPTERS 里直接写 `frames: OPENING_TITLE_FRAMES` ——
 * 因为 CHAPTERS 是模块级求值，而循环依赖（timeline → scenes → ...）
 * 可能让那边导出还没初始化，Remotion 拿到 NaN。
 * 所以统一放进 chapterFrames() 里按 id 查，那时所有模块都已就绪。
 */
const SCENE_FRAMES: Record<string, number> = {
  OpeningTitle: OPENING_TITLE_FRAMES,
  OpeningDemo: OPENING_DEMO_FRAMES,
  ModeFlowDemo: MODE_FLOW_DEMO_FRAMES,
  ToolSdkDemo: TOOLSDK_DEMO_FRAMES,
  LuaPackDemo: LUAPACK_DEMO_FRAMES,
  VSCodeDemo: VSCODE_DEMO_FRAMES,
  SopDemo: SOP_DEMO_FRAMES,
  ExperienceDemo: EXP_DEMO_FRAMES,
  CompareDemo: COMPARE_DEMO_FRAMES,
  OutroDemo: OUTRO_DEMO_FRAMES,
};

export type Chapter = {
  /** Composition id，也用于单独渲染 */
  id: string;
  /** 字幕/章节名，仅做标记 */
  title: string;
  /** 音频文件名（public/audio 下），没有就先留空 */
  audio?: string;
  /** 时长（秒），配音就位前先用占位值 */
  seconds: number;
  /** 可选：帧数精确值。给了就忽略 seconds，避免小数舍入漂移 */
  frames?: number;
  /** 可选：传给场景组件的默认 props，Studio 里可实时调 */
  props?: Record<string, unknown>;
};

/**
 * 帧数写死，不从场景模块 import 常量。
 * 之前 `frames: OPENING_DEMO_FRAMES` 会让 Remotion 拿到 NaN ——
 * 场景模块求值时导出还没初始化。改时长先改这里，再回场景里对齐。
 *
 * 直接在这张表里挑要渲染的章节（起播点落在哪一章，就从哪一章开始）。
 *
 * 现在整片只有一条 story（scenes/OpeningDemo.tsx），七段一收尾：
 *   ① 提需求→定方案 560
 *   ② 上下文清一遍 440
 *   ③ 方向确认五轮问答 730
 *   ④ 导航拖动多选整批排除 430
 *   ⑤ 连续指令摘要：一次问 vs 分开问 860
 *   ⑥ 超长上下文：排除至此 / 简写至此 / 保留 970
 *   幕间字卡「人控制一切」120
 *   ⑦ 输入区 → 吸底 → 开始节点摆待选 → 点一条 → 链路九格带着消息跑完 → 点开流程弹窗 → 横向滑动 1742
 * 合计 5972。
 *
 * 后面按 DESIGN 顺序接已有场景（第二章起都是现成组件，各自独立成章，Main 拼接）：
 *   ModeFlowDemo 3086  模式切换那条流        DESIGN 28–34
 *   ToolSdkDemo  3590  业务前端接 AI         DESIGN 44–49
 *   LuaPackDemo  1480  lua 包装              DESIGN 37–38
 *   VSCodeDemo    870  VS Code 插件          DESIGN 47
 *   SopDemo      1122  SOP 三合一            DESIGN 49–50
 *   ExperienceDemo 1240 经验系统四块闭环     DESIGN 51–52
 *   OutroDemo     620  开源                  DESIGN 53
 * 全片合计 18026 帧（600.9 秒）。
 */
export const CHAPTERS: Chapter[] = [
  {
    id: 'OpeningTitle',
    title: '片头：Lumina 一个全新范式的 Agent',
    seconds: 28,
    frames: 840,
  },
  {
    id: 'OpeningDemo',
    title: '从提需求到定方案 · 方向确认 · 连续指令 · 超长上下文 · 输入区接流程',
    seconds: 199.1,
    frames: 5972,
    props: {msgWidth: 1600},
  },
  {
    id: 'ModeFlowDemo',
    title: '切换模式：模式 = 工具集，放在流里开头',
    seconds: 102.9,
    frames: 3086,
  },
  {
    id: 'ToolSdkDemo',
    title: '给业务前端接 AI · npm 包注册 · 预览审核执行',
    seconds: 119.7,
    frames: 3590,
  },
  {
    id: 'LuaPackDemo',
    title: 'lua 包装：命令行变参数 · 多命令合成一个 · 模式里放行',
    seconds: 49.3,
    frames: 1480,
  },
  {id: 'VSCodeDemo', title: 'VS Code 编辑插件', seconds: 29, frames: 870},
  {
    id: 'SopDemo',
    title: 'SOP：流程 / 模式定义 / 策略定义三合一，可分享',
    seconds: 37.4,
    frames: 1122,
  },
  {
    id: 'ExperienceDemo',
    title: '经验系统：灵感 / 资产 / 目标 / 结论，目标拆解倒推',
    seconds: 41.3,
    frames: 1240,
  },
  {
    id: 'CompareDemo',
    title: '对比其他 Agent：黑盒 / 要写代码 / 插件能把宿主搞崩',
    seconds: 42,
    frames: 1260,
  },
  {id: 'OutroDemo', title: '开源收尾', seconds: 20.7, frames: 620},
];

export const chapterFrames = (c: Chapter) =>
  SCENE_FRAMES[c.id] ?? c.frames ?? Math.round(c.seconds * FPS);

/** 主片总帧数。Remotion 要求 > 0，没章节时保底 1 帧 */
export const totalFrames = () =>
  Math.max(1, CHAPTERS.map(chapterFrames).reduce((a, b) => a + b, 0));

/** 每个章节在主片中的起始帧 */
export const starts = () =>
  CHAPTERS.reduce<{id: string; from: number; durationInFrames: number}[]>(
    (acc, c) => {
      const prev = acc[acc.length - 1];
      const from = prev ? prev.from + prev.durationInFrames : 0;
      acc.push({id: c.id, from, durationInFrames: chapterFrames(c)});
      return acc;
    },
    [],
  );
