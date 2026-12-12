// 章节时间轴：配音定稿后，用音频真实时长替换 seconds。
// 好处：Main 只读这一张表，章节改动不影响别处。

import {FPS} from './theme';
import {CONTEXT_FRAMES} from './scenes/Context';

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
};

export const CHAPTERS: Chapter[] = [
  {id: 'Intro', title: '开场 · 手动挡', seconds: 12},
  // Context 的总帧数由镜头内的 STEP 求和得出，改分段自动同步
  {id: 'Context', title: '上下文手控', seconds: CONTEXT_FRAMES / FPS, frames: CONTEXT_FRAMES},
  {id: 'SceneAbility', title: '场景 · 能力 · 引导', seconds: 11},
  {id: 'ScenarioCompare', title: '场景对比 · 三个指令', seconds: 12},
  {id: 'SopFlow', title: 'SOP 六节点', seconds: 14},
  {id: 'ModeTool', title: '模式与人类导航', seconds: 13},
  {id: 'ToolFive', title: '工具五段注册', seconds: 11},
  {id: 'ReverseMcp', title: '反向注册与状态', seconds: 13},
  {id: 'PolicyChain', title: '策略链', seconds: 11},
  {id: 'ApprovalPersist', title: '审批与持久化', seconds: 13},
  {id: 'LuaMacro', title: 'Lua 工具宏', seconds: 9},
  {id: 'Growth', title: '个人成长', seconds: 10},
  {id: 'Ending', title: '收尾', seconds: 7},
];

export const chapterFrames = (c: Chapter) =>
  c.frames ?? Math.round(c.seconds * FPS);

/** 主片总帧数 */
export const totalFrames = () =>
  CHAPTERS.map(chapterFrames).reduce((a, b) => a + b, 0);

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
