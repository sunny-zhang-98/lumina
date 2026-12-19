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

/** action.type → 默认音效。
 *
 *  ⚠️ 音效已收敛成 5 个语义（见 sfx.ts）：
 *    click   操作/选择/开关
 *    send    消息发出
 *    reply   消息��来
 *    advance 流程推进一格
 *    settle  落点 / 结论
 *  这张表里只允许出现这 5 个名字 —— 之前 25 个，观众听糊涂了。
 *  camera 不再有音效（原来映射到 scene，scene 已删除）。 */
const DEFAULT_SFX: Record<string, SfxName> = {
  send: 'send',
  reply: 'reply',
  markTurn: 'click',
  mark: 'click',
  render: 'click',
  select: 'click',
  dragSelect: 'click',
  bulk: 'click',
  nav: 'click',
  inputBar: 'click',
  windowFrom: 'click',
  windowSummarize: 'click',
  scroll: 'click',
  stick: 'click',
  pickChoice: 'advance',
  advance: 'advance',
  flowModal: 'click',
  modalPan: 'click',
  type: 'click',
  typeText: 'click',
  error: 'settle',
  fail: 'settle',
  delete: 'click',
  remove: 'click',
  tick: 'click',
};

/** 明确「没声音」的步骤类型 —— 走这里就不在前面的表里兜底
 *  （resolve 末尾的 `step.target ? 'click' : null` 会误伤它们） */
const SILENT_ACTIONS: ReadonlySet<string> = new Set(['camera', 'whoosh']);

export type SfxCue = {
  /** 相对章节起点的帧 */
  at: number;
  name: SfxName;
};

/** 一步该出什么声；无 → null。
 *  返回值**只会是 5 个语义之一**（click/send/reply/advance/settle）
 *  或 null —— 之前的 markTurn 三分支 / render 开关分支都合并成 click 了。 */
const resolve = (
  step: {type?: string; sfx?: SfxName | null; target?: string},
  defs: Record<string, ActionDef<never>>,
): SfxName | null => {
  if (step.sfx === null) return null;
  if (step.sfx) return step.sfx;
  // card（幕间字）不再有音效 —— 改成压低 BGM（见 cardDuck.ts），这里放空
  if (step.type === 'card') return null;

  const def = step.type ? defs[step.type] : undefined;
  if (def) {
    if (def.sfx === null) return null;
    if (def.sfx) return def.sfx;
  }

  const type = step.type;
  if (!type) return null;

  // 明确静音的类型（镜头推拉 / whoosh）—— 不能落到末尾的 'click' 兜底
  if (SILENT_ACTIONS.has(type)) return null;

  if (type === 'click') return 'click';
  const base = DEFAULT_SFX[type];
  if (base) return base;
  return step.target ? 'click' : null;
};

/** 精简档：只保留「信息量大」的 2 个语义，其余全丢。
 *  用于音效太密、听着吵的场景（OpeningDemo / ModeFlowDemo）。
 *  为什么是这 2 个：
 *    send   消息发出 —— 内容推进的主线
 *    reply  消息回来 —— 对话的「句号」
 *  click（点/选/悬停/开关）在密集的操作串里只是噪声，退化成「哒哒哒」。
 *  advance 也丢 —— 流程推进在画面上已经很明显。
 *  幕间字不再发声（改成压低 BGM，见 cardDuck.ts）。 */
export const SPARSE_SFX: readonly SfxName[] = ['send', 'reply'];

/** 同帧去重：同一个 at 上只留一个（优先级：send > reply > advance > settle > click）。
 *  场景里常有「点一下 + 紧接着的步骤」落在同一帧（选 3 个 = 3 个 select 叠在一起），
 *  不去重就是 3 声同响，听着像故障。 */
const NAME_PRIORITY: Record<string, number> = {
  send: 0,
  reply: 1,
  advance: 2,
  settle: 3,
  click: 4,
};

/** story → 全部音效时刻（不含章节开头的转场） */
export const sfxTrack = (
  story: Story<unknown, unknown>,
  defs: Record<string, ActionDef<never>>,
  opts?: {only?: readonly SfxName[]},
): SfxCue[] => {
  const raw: SfxCue[] = [];
  for (let i = 0; i < story.steps.length; i++) {
    const step = story.steps[i] as unknown as {
      type?: string;
      sfx?: SfxName | null;
      target?: string;
    };
    const name = resolve(step, defs);
    if (!name) continue;
    if (opts?.only && !opts.only.includes(name)) continue;
    // 生效帧 = 步首，和 state() 同一个点
    raw.push({at: story.starts[i], name});
  }

  // 同帧去重（保留优先级高的那个）
  const byAt = new Map<number, SfxCue>();
  for (const c of raw) {
    const prev = byAt.get(c.at);
    if (!prev || (NAME_PRIORITY[c.name] ?? 9) < (NAME_PRIORITY[prev.name] ?? 9)) {
      byAt.set(c.at, c);
    }
  }
  return [...byAt.values()].sort((a, b) => a.at - b.at);
};
