// story → 音效时刻表。
//
// 音效帧位和 action 同源：和字幕 noteStart 那次踩的坑同一个道理 ——
// 手写绝对帧，story 一改（插一步 / 改 dur）全部错位。
// 这里直接从 Step 推：step 起点 + delayOf(step) 就是它生效的那一帧。
//
// 优先级：
//   1. step.sfx 显式给了 → 用它（null = 明确不要）
//   2. interlude → cut
//   3. action.type 走 DEFAULT_SFX
//   4. 什么都没有 → 不出声

import type {Step, Story} from './story';
import type {SfxName} from './sfx';
import {CLICK_SETTLE, FPS} from './timing';

/** action.type → 默认音效 */
const DEFAULT_SFX: Record<string, SfxName> = {
  send: 'send',
  reply: 'reply',
  markTurn: 'click', // 具体 keep/exclude/summarize 需要看 mark 字段，见 resolve
  mark: 'click',
  render: 'toggleOn', // on=false 时换成 toggleOff，见 resolve
  select: 'click',
  dragSelect: 'click',
  bulk: 'click',
  nav: 'open',
  inputBar: 'open',
  windowFrom: 'click',
  windowSummarize: 'click',
  scroll: 'click',
  stick: 'click',
  pickChoice: 'pick',
  advance: 'advance',
  flowModal: 'modalOpen',
  modalPan: 'pan',
};

export type SfxCue = {
  /** 相对章节起点的帧 */
  at: number;
  name: SfxName;
};

/** 一步该出什么声；无 → null */
const resolve = (step: Step<unknown>): SfxName | null => {
  if (step.sfx === null) return null;
  if (step.sfx) return step.sfx;
  if (step.interlude) return 'cut';

  const a = step.action as {type?: string; mark?: string; on?: boolean} | undefined;
  if (!a?.type) return null;

  // markTurn：按标记分三档
  if (a.type === 'markTurn') {
    if (a.mark === 'keep') return 'keep';
    if (a.mark === 'exclude') return 'exclude';
    if (a.mark === 'summarize') return 'summarize';
    return 'click';
  }
  // render：开 / 关
  if (a.type === 'render') return a.on === false ? 'toggleOff' : 'toggleOn';
  // 有 target 的一律有一下点击（即使 type 没配）；但不要盖掉上面更具体的
  const base = DEFAULT_SFX[a.type];
  if (base) return base;
  return step.target ? 'click' : null;
};

/** story → 全部音效时刻（不含章节开头的转场） */
export const sfxTrack = (story: Story<unknown, unknown>): SfxCue[] => {
  const cues: SfxCue[] = [];
  for (let i = 0; i < story.steps.length; i++) {
    const step = story.steps[i];
    const name = resolve(step);
    if (!name) continue;
    // 和 action 同一个生效帧：有 target 就等鼠标落到，否则就是 step 起点
    const delay = step.delay ?? (step.target ? CLICK_SETTLE : 0);
    cues.push({at: story.starts[i] + delay, name});
  }
  return cues;
};

/** 秒 → 帧 */
export const msToFrames = (ms: number) => Math.round((ms / 1000) * FPS);
