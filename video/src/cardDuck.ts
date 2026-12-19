// 幕间字（card）时间表 —— BGM 在这些时刻「让路」（ducking）。
//
// ── 为什么 ────────────────────────────────────────────────────────────
//   幕间字出现时，画面停下来打一行字。原来给它配了编钟「咚」一下，
//   但这声 cue 和画面上的停顿是两套东西，听感割裂；用户反馈「不要钟声」。
//
//   现在的做法：**不发声，改成压低 BGM**。字出现时音乐退下去，
//   观众的注意力自然落到字上 —— 「静一下」本身就是提示。
//
// ── DN 多少 ───────────────────────────────────────────────────────────
//   DUCK_DB = -9dB：BGM 原本 -24~-32dB，压 9dB 后基本退到背景，
//   但不至于完全消失（完全静音会显得「断掉了」）。
//   形状：进 6 帧 ramp → 保持 → 出 12 帧 ramp（出比进慢，收得自然）。
//
// ── 怎么算的 ─────────────────────────────────────────────────────────
//   只有 story 里的 card 步骤才有音效帧位，所以直接从 scene 模块的
//   STORY 里找 type === 'card' 的 step（starts[i] 就是起点）。
//   story 的 frames 已经包含对齐后的时长 —— 和画面同源。
//
// ⚠️ 循环依赖：scene → timeline.ts（CHAPTERS）→ scene
//   所以这里不能 import CHAPTERS。改成「首次调用时」再惰性 require，
//   那时所有模块都已求值完成。

import type {Story} from './timeline/timeline';
import {starts} from './timeline';
import {OPENING_STORY} from './scenes/OpeningDemo';
import {MODE_FLOW_STORY} from './scenes/ModeFlowDemo';
import {TOOLSDK_STORY} from './scenes/ToolSdkDemo';
import {LUAPACK_STORY} from './scenes/LuaPackDemo';
import {SOP_STORY} from './scenes/SopDemo';
import {COMPARE_STORY} from './scenes/CompareDemo';
import {OUTRO_STORY} from './scenes/OutroDemo';
import {OPENING_TITLE_STORY} from './scenes/OpeningTitle';

/** 幕间字期间 BGM 的压低量（dB） */
export const CARD_DUCK_DB = -9;

/** 进 / 出的 ramp 帧数（30fps） */
export const CARD_DUCK_IN = 6;
export const CARD_DUCK_OUT = 12;

export type DuckSpan = {
  /** 全片绝对帧：幕间字开始 */
  from: number;
  /** 持续帧数 */
  dur: number;
};

/** 某章节 story 里所有 card 步骤的 [起点, 时长]，相对章节起点 */
export const cardSpansOfStory = (
  story: Story<unknown, unknown>,
): {from: number; dur: number}[] => {
  const out: {from: number; dur: number}[] = [];
  for (let i = 0; i < story.steps.length; i++) {
    const s = story.steps[i] as unknown as {type?: string};
    if (s.type !== 'card') continue;
    out.push({from: story.starts[i], dur: story.durs[i]});
  }
  return out;
};

/** 全片的幕间字时间段（绝对帧）。
 *
 *  ⚠️ 这里 **静态 import 各章 story**，看起来有循环依赖
 *  （scenes → timeline → ... ），但：
 *    · timeline.ts 只 import 各章的 *_FRAMES 常量，不 import cardDuck；
 *    · cardDuck 只在 **运行时被 Main 调用**（组件 render 时），
 *      那时所有模块的顶层求值早就完成了。
 *  所以是安全的。 */
export const cardDuckSpans = (): DuckSpan[] => {
  const layout = starts();

  const STORY_OF: Record<string, Story<unknown, unknown>> = {
    OpeningTitle: OPENING_TITLE_STORY as unknown as Story<unknown, unknown>,
    OpeningDemo: OPENING_STORY as unknown as Story<unknown, unknown>,
    ModeFlowDemo: MODE_FLOW_STORY as unknown as Story<unknown, unknown>,
    ToolSdkDemo: TOOLSDK_STORY as unknown as Story<unknown, unknown>,
    LuaPackDemo: LUAPACK_STORY as unknown as Story<unknown, unknown>,
    SopDemo: SOP_STORY as unknown as Story<unknown, unknown>,
    CompareDemo: COMPARE_STORY as unknown as Story<unknown, unknown>,
    OutroDemo: OUTRO_STORY as unknown as Story<unknown, unknown>,
  };

  const spans: DuckSpan[] = [];
  for (const ch of layout) {
    const story = STORY_OF[ch.id];
    if (!story) continue;
    for (const s of cardSpansOfStory(story)) {
      spans.push({from: ch.from + s.from, dur: s.dur});
    }
  }
  return spans;
};

/** 给定绝对帧，返回 BGM 的 ducking 增益（0..1，1 = 不压低）。
 *  形状：进 CARD_DUCK_IN 帧 ramp 下 → 保持 → 出 CARD_DUCK_OUT 帧 ramp 上。
 *  多个 span 重叠时取最小（压得最深）。 */
export const duckGainAt = (spans: DuckSpan[], frame: number): number => {
  const floor = Math.pow(10, CARD_DUCK_DB / 20);
  let g = 1;
  for (const s of spans) {
    const t = frame - s.from;
    if (t < -CARD_DUCK_IN || t > s.dur + CARD_DUCK_OUT) continue;
    let v: number;
    if (t < 0) {
      // 进：从 1 降到 floor
      const p = (t + CARD_DUCK_IN) / CARD_DUCK_IN;
      v = 1 + (floor - 1) * (p * p * (3 - 2 * p));
    } else if (t <= s.dur) {
      v = floor;
    } else {
      // 出：从 floor 回到 1
      const p = (t - s.dur) / CARD_DUCK_OUT;
      v = floor + (1 - floor) * (p * p * (3 - 2 * p));
    }
    if (v < g) g = v;
  }
  return g;
};
