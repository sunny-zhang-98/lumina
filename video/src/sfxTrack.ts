// story → 音效时刻表。
//
// 音效帧位和 action 同源 —— 手写绝对帧，story 一改就全部错位。
//
// 优先级：
//   1. step.sfx 显式给了 → 用它（null = 明确不要）
//   2. card → cut
//   3. action.type 在 DEFS 里登记了 sfx → 用它
//   4. action.type 走 DEFAULT_SFX
//   5. 什么都不认 → 有 target 的给 click，否则不出声

import type {ActionDef, Story} from './timeline/timeline';
import type {SfxName} from './sfx';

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
const resolve = (
  step: {type?: string; sfx?: SfxName | null; target?: string},
  defs: Record<string, ActionDef<never>>,
): SfxName | null => {
  if (step.sfx === null) return null;
  if (step.sfx) return step.sfx;
  if (step.type === 'card') return 'cut';

  const def = step.type ? defs[step.type] : undefined;
  if (def) {
    if (def.sfx === null) return null;
    if (def.sfx) return def.sfx;
  }

  const a = step as {mark?: string; on?: boolean};
  const type = step.type;
  if (!type) return null;

  // markTurn：按标记分三档
  if (type === 'markTurn') {
    if (a.mark === 'keep') return 'keep';
    if (a.mark === 'exclude') return 'exclude';
    if (a.mark === 'summarize') return 'summarize';
    return 'click';
  }
  // render：开 / 关
  if (type === 'render') return a.on === false ? 'toggleOff' : 'toggleOn';
  // click 步骤自带一下点击声；其它动作按上面的表
  if (type === 'click') return 'click';
  const base = DEFAULT_SFX[type];
  if (base) return base;
  return step.target ? 'click' : null;
};

/** story → 全部音效时刻（不含章节开头的转场） */
export const sfxTrack = (
  story: Story<unknown, unknown>,
  defs: Record<string, ActionDef<never>>,
): SfxCue[] => {
  const cues: SfxCue[] = [];

  for (let i = 0; i < story.steps.length; i++) {
    const step = story.steps[i] as unknown as {
      type?: string;
      sfx?: SfxName | null;
      target?: string;
    };
    const name = resolve(step, defs);
    if (!name) continue;
    // 生效帧 = 步首，和 state() 同一个点
    cues.push({at: story.starts[i], name});
  }
  return cues;
};
