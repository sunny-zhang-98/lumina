import type {BlockMark, StackBlock, StackState} from './ContextStack';
import {CLICK_SETTLE} from '../timing';

// 上下文块堆叠 —— 状态机。和 contextActions 同一套写法：
// 展示只认 state，state 只有一条路能变：执行 action。
// 块的内容、id 全写在 action 里，进 state 前就定好。

/** 块数据：时间和标记由 reduce 补 */
type BlockSeed = Omit<
  StackBlock,
  'bornFrame' | 'deadFrame' | 'flag' | 'kind' | 'mark' | 'restore'
> & {kind?: 'turn' | 'doc'};

export type StackAction =
  /** 加一块到末尾 */
  | {type: 'add'; block: BlockSeed}
  /** 把 ids 这几块压成一块压缩文档，插在原位置 */
  | {type: 'compress'; ids: string[]; doc: Omit<BlockSeed, 'kind'>}
  /** 撤销压缩：文档退回去，原来那几块重新长出来 */
  | {type: 'uncompress'; id: string}
  /** 给某块打标记：保留原文 / 不进上下文 / 压成一行 */
  | {type: 'mark'; id: string; kind: BlockMark}
  /** 直接撤掉 */
  | {type: 'drop'; ids: string[]}
  /** 给某块挂评语（「会丢约束、例外」这类），红色描边 */
  | {type: 'flag'; id: string; note: string}
  /** 让它左右摇一下——这回真装不下了 */
  | {type: 'swing'; id: string};

export const EMPTY_STACK: StackState = {blocks: []};

export const reduce = (s: StackState, a: StackAction, at = 0): StackState => {
  switch (a.type) {
    case 'add':
      return {
        blocks: [
          ...s.blocks,
          {...a.block, kind: a.block.kind ?? 'turn', bornFrame: at},
        ],
      };

    case 'compress': {
      const hit = new Set(a.ids);
      const idx = s.blocks.findIndex((b) => hit.has(b.id));
      if (idx < 0) return s;
      const marked = s.blocks.map((b) =>
        hit.has(b.id) ? {...b, deadFrame: at} : b,
      );
      const next = [...marked];
      next.splice(idx, 0, {
        ...a.doc,
        kind: 'doc',
        bornFrame: at,
        restore: [...a.ids],
      });
      return {blocks: next};
    }

    case 'uncompress': {
      const doc = s.blocks.find((b) => b.id === a.id);
      if (!doc?.restore) return s;
      const back = new Set(doc.restore);
      return {
        blocks: s.blocks.map((b) => {
          if (b.id === a.id) return {...b, deadFrame: at};
          // 恢复的块晚一点长回来，别和文档塌缩撞在同一帧
          if (back.has(b.id)) return {...b, deadFrame: undefined, bornFrame: at + 12};
          return b;
        }),
      };
    }

    case 'mark':
      return {
        blocks: s.blocks.map((b) =>
          b.id === a.id ? {...b, mark: {kind: a.kind, at}} : b,
        ),
      };

    case 'drop': {
      const hit = new Set(a.ids);
      return {
        blocks: s.blocks.map((b) => (hit.has(b.id) ? {...b, deadFrame: at} : b)),
      };
    }

    case 'flag':
      return {
        blocks: s.blocks.map((b) =>
          b.id === a.id ? {...b, flag: {note: a.note, at}} : b,
        ),
      };

    case 'swing':
      return {
        blocks: s.blocks.map((b) =>
          b.id === a.id ? {...b, swingAt: at} : b,
        ),
      };
  }
};

// ---------------------------------------------------------------- 时间轴

/** 带时间点的动作：at = 生效帧；target 是鼠标要点的 data-click 值 */
export type TimedStackAction = {
  at: number;
  action: StackAction;
  target?: string;
};

/**
 * 取 time 之前已生效的动作。带 target 的等鼠标按下那一帧再生效，
 * 与 contextActions.doneBy 同义（那边绑了 TimedAction 类型，这里再写一遍）。
 */
export const doneBy = (flow: TimedStackAction[], time: number): TimedStackAction[] =>
  flow.filter((e) => (e.target ? e.at + CLICK_SETTLE : e.at) <= time);

/** 从空状态依次执行。块的出生帧 = 它进来那一刻动作的 at */
export const replay = (done: TimedStackAction[]): StackState =>
  done.reduce((s, e) => reduce(s, e.action, e.at), EMPTY_STACK);
