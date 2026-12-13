// 章节时间轴：配音定稿后，用音频真实时长替换 seconds。
// 好处：Main 只读这一张表，章节改动不影响别处。

import {FPS} from './theme';
import {CONTEXT_DEMO_FRAMES} from './scenes/ContextDemo';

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

/** 空骨架：章节按需追加 */
export const CHAPTERS: Chapter[] = [
  {
    id: 'ContextDemo',
    title: '上下文手控组件动作一览',
    // 时长以场景里的 BEATS 之和为准，这里只做占位说明
    seconds: CONTEXT_DEMO_FRAMES / FPS,
    frames: CONTEXT_DEMO_FRAMES,
  },
];

export const chapterFrames = (c: Chapter) => c.frames ?? Math.round(c.seconds * FPS);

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
