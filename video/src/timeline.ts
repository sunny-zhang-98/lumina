// 章节时间轴：每章的帧数都从场景导出的 *_FRAMES 来（story 自己算的），
// 这里只排章节顺序、标题、props。Main 只读这一张表，章节改动不影响别处。

import {OPENING_TITLE_FRAMES} from './scenes/OpeningTitle';
import {OPENING_DEMO_FRAMES} from './scenes/OpeningDemo';
import {PREVIEW_SOP_FRAMES} from './scenes/PreviewSop';
import {PREVIEW_POLICY_FRAMES} from './scenes/PreviewPolicy';
import {PREVIEW_REGISTRY_FRAMES} from './scenes/PreviewRegistry';
import {PREVIEW_WRAP_FRAMES} from './scenes/PreviewWrap';
import {PREVIEW_CONTEXT_FRAMES} from './scenes/PreviewContext';
import {MODE_FLOW_DEMO_FRAMES} from './scenes/ModeFlowDemo';
import {TOOLSDK_DEMO_FRAMES} from './scenes/ToolSdkDemo';
import {LUAPACK_DEMO_FRAMES} from './scenes/LuaPackDemo';
import {SOP_DEMO_FRAMES} from './scenes/SopDemo';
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
  PreviewSop: PREVIEW_SOP_FRAMES,
  PreviewPolicy: PREVIEW_POLICY_FRAMES,
  PreviewRegistry: PREVIEW_REGISTRY_FRAMES,
  PreviewWrap: PREVIEW_WRAP_FRAMES,
  PreviewContext: PREVIEW_CONTEXT_FRAMES,
  ModeFlowDemo: MODE_FLOW_DEMO_FRAMES,
  ToolSdkDemo: TOOLSDK_DEMO_FRAMES,
  LuaPackDemo: LUAPACK_DEMO_FRAMES,
  SopDemo: SOP_DEMO_FRAMES,
  CompareDemo: COMPARE_DEMO_FRAMES,
  OutroDemo: OUTRO_DEMO_FRAMES,
};

export type Chapter = {
  /** Composition id，也用于单独渲染 */
  id: string;
  /** 章节名 / 字幕，仅做标记 */
  title: string;
  /** 音频文件名（public/audio 下），没有就先留空 */
  audio?: string;
  /** 可选：传给场景组件的默认 props，Studio 里可实时调 */
  props?: Record<string, unknown>;
};

/**
 * 章节表。时长不在这里写 —— 全部由场景 story 算出来，见 SCENE_FRAMES。
 *
 * 直接在这张表里挑要渲染的章节（起播点落在哪一章，就从哪一章开始）。
 */
export const CHAPTERS: Chapter[] = [
  {id: 'OpeningTitle', title: '片头：Lumina 一个全新范式的 Agent'},
  {id: 'PreviewSop', title: '预览：SOP 流程 · 用户节点后多分支'},
  {id: 'PreviewPolicy', title: '预览：工具放行策略化 · 按目录限改几行'},
  {id: 'PreviewRegistry', title: '预览：反向工具注册 · 前端标签页主动注册'},
  {id: 'PreviewWrap', title: '预览：内置工具包装 · 一串命令包成一个工具'},
  {id: 'PreviewContext', title: '预览：手动上下文管理 · 删 / 简写 / 保留'},
  {
    id: 'OpeningDemo',
    title: '从提需求到定方案 · 方向确认 · 连续指令 · 超长上下文 · 输入区接流程',
    props: {msgWidth: 1600},
  },
  {id: 'ModeFlowDemo', title: '切换模式：模式 = 工具集，放在流里开头'},
  {id: 'ToolSdkDemo', title: '给业务前端接 AI · npm 包注册 · 预览审核执行'},
  {id: 'LuaPackDemo', title: 'lua 包装：浏览器流程包成工具 · 只露参数 · 模式里放行'},
  {id: 'SopDemo', title: 'SOP：流程 / 模式定义 / 策略定义三合一，可分享'},
  {id: 'CompareDemo', title: '对比其他 Agent：黑盒 / 要写代码 / 插件能把宿主搞崩'},
  {id: 'OutroDemo', title: '开源收尾'},
];

export const chapterFrames = (c: Chapter): number => {
  const f = SCENE_FRAMES[c.id];
  if (f === undefined) throw new Error(`章节 ${c.id} 没有对应的 *_FRAMES 导出`);
  return f;
};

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
