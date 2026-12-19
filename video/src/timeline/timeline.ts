// 时间线：一个场景一张步骤表，帧由 frames 顺序累加得出。
//
// 三条规矩：
//   1. 数字只有一处 —— 每步的 frames，以及光标那张段表。别处不写绝对帧。
//   2. 对外只查步骤：at('bulk') 给这一步的起止与时长；步内怎么分
//      （移动/停住/按下）是组件自己的事，不对外暴露。
//   3. 生效帧 = 这一步的起点。状态机只判这个，不另加常数。

import {clickSpans, dragSpans} from './click';
import {accumulate} from './seg';
import {alignStepsToGrid} from './align';
import type {SfxName} from '../sfx';

/** 框架内置的类型：只演时间，不进状态机 */
export const BUILTIN: ReadonlySet<string> = new Set(['pause', 'card', 'camera', 'click', 'drag']);

/** 框架内置四类 —— 和任何状态机无关 */
export type Builtin =
  | {type: 'pause'; frames: number}
  | {type: 'card'; frames: number; text: string; big?: boolean}
  | {type: 'camera'; frames: number; move: 'push' | 'pull' | 'pan'; amount?: number}
  /**
   * 纯鼠标点击：只演「走过去 → 悬停 → 按下 → 涟漪」，没有副作用。
   * 时长不写 —— 光标段表总长就是这一步的长度。
   * hoverClass / pressClass 是「被指到时那个元素」要临时挂上的类名，
   * 由光标自己去加，不用别的组件知道。
   */
  | {
      type: 'click';
      target: string;
      dragTo?: string;
      hoverClass?: string;
      pressClass?: string;
    }
  /**
   * 纯鼠标拖动：按住 from 拖到 to，再抬起。没有副作用 ——
   * 选中了哪些行由 action 自己说。时长同样不写 —— 拖动段表总长就是这一步的长度。
   */
  | {
      type: 'drag';
      from: string;
      to: string;
      /** 拖过时一行行写进选区 */
      keys: string[];
    };

/** 每步共有的字段。没有 target —— 谁点谁由动作自己声明 */
export type Common = {
  /** 这步的名字，at() 靠它查 */
  id?: string;
  /** 覆盖默认时长 */
  frames?: number;
  /** 覆盖音效；null = 这步不要声音 */
  sfx?: SfxName | null;
};

export type Step<A> = (A | Builtin) & Common;

/** 动作登记表里每项：默认时长、默认音效 */
/**
 * 动作登记表里每项：只有默认时长和默认音效。
 * 没有 target / dragTo / hover —— 同一个 type 点的可能是不同按钮，谁点谁写在动作实例上。
 */
export type ActionDef<A = unknown> = {
  frames?: number | ((a: A) => number);
  sfx?: SfxName | null;
};

/** at(id) 的返回：这一步从哪帧开始、多长、到哪帧结束 */
export type At = {
  from: number;
  dur: number;
  to: number;
};

export type CursorStep = {
  from: number;
  duration: number;
  target: string;
  dragTo?: string;
};

/** 当前走到哪一步 */
export type NowStep<A> = {
  step: Step<A>;
  index: number;
  /** 相对帧：当前帧 - 这步起点 */
  d: number;
  /** 这一步多长 */
  dur: number;
  /** 进度 0..1 */
  p: number;
};

export type Story<S, A> = {
  frames: number;
  steps: Step<A>[];
  starts: number[];
  durs: number[];
  /** 帧 → 状态：跑到某一步的末尾就 reduce 那一步的动作 */
  state: (time: number) => S;
  /** 步骤 id → 这一步的起始帧 */
  at: (id: string) => At;
  /** 步骤 id → 下标 */
  indexOf: (id: string) => number;
  /** 帧 → 当前在哪一步、走了几成 */
  now: (time: number) => NowStep<A>;
  /** 某一步走了几成（0..1），给组件直接用 */
  progressOf: (time: number, id: string) => number;
};

export function makeStory<S, A extends {type: string}>(
  init: S,
  reduce: (s: S, a: A, at: number) => S,
  defs: Partial<Record<A['type'], ActionDef<A>>>,
  steps: Step<A>[],
  align?: {grid: number; keyTypes: string[]; phase?: number},
): Story<S, A> {
  if (!steps.length) throw new Error('时间线是空的');

  // ── 节拍对齐（可选）：让关键 step 的起点落在鼓点网格上 ────────────────
  //   先按原 frames 累加出 starts，再交给 alignStepsToGrid 微调。
  //   对齐后再重新累加 —— 所有 starts / at() / now() 用的是**对齐后**的。
  if (align) {
    const durs0 = steps.map((s) => (s.frames !== undefined ? s.frames : 0));
    const {spans: sp0} = accumulate(
      steps.map((s, i) => ({name: s.id ?? `#${i}`, frames: durs0[i]})),
    );
    const st0 = sp0.map((x) => x.from);
    const total0 = sp0.length ? sp0[sp0.length - 1].to : 0;
    const res = alignStepsToGrid(
      steps as unknown as A[],
      st0,
      total0,
      align.grid,
      align.keyTypes,
      align.phase ?? 0,
    );
    steps = res.steps as unknown as Step<A>[];
    // eslint-disable-next-line no-console
    if (res.changed) console.log(`[align] ${res.changed} 步调整, 净 ${res.totalDelta} 帧`);
  }

  // ── 每步多长：写了 frames 用它；否则问登记表
  const durOf = (s: Step<A>): number => {
    if (s.frames !== undefined) return s.frames;
    const any = s as unknown as {type: string};
    const def = defs[any.type as A['type']];
    if (!def || def.frames === undefined) {
      throw new Error(`这个动作没登记默认时长: ${any.type}`);
    }
    return typeof def.frames === 'function'
      ? def.frames(s as unknown as A)
      : def.frames;
  };

  // ── 累加出每步起点（和段表用同一个 accumulate）
  const durs = steps.map(durOf);
  const {spans, total} = accumulate(
    steps.map((s, i) => ({name: s.id ?? `#${i}`, frames: durs[i]})),
  );
  const starts = spans.map((s) => s.from);
  const endOf = (i: number) => starts[i] + durs[i];

  const idIndex = new Map<string, number>();
  steps.forEach((s, i) => {
    if (s.id) idIndex.set(s.id, i);
  });

  const indexOf = (id: string): number => {
    const i = idIndex.get(id);
    if (i === undefined) throw new Error(`时间线上没有这个步骤: ${id}`);
    return i;
  };

  const at = (id: string): At => {
    const i = indexOf(id);
    return {from: starts[i], dur: durs[i], to: starts[i] + durs[i]};
  };

  const now = (time: number): NowStep<A> => {
    let i = 0;
    for (let k = 0; k < steps.length; k++) {
      if (starts[k] <= time) i = k;
      else break;
    }
    const d = Math.max(0, Math.min(durs[i], time - starts[i]));
    return {
      step: steps[i],
      index: i,
      d,
      dur: durs[i],
      p: durs[i] > 0 ? d / durs[i] : 1,
    };
  };

  const progressOf = (time: number, id: string): number => {
    const i = indexOf(id);
    if (durs[i] <= 0) return 1;
    return Math.max(0, Math.min(1, (time - starts[i]) / durs[i]));
  };

  return {
    frames: total,
    steps,
    starts,
    durs,
    at,
    indexOf,
    now,
    progressOf,

    /** 生效帧 = 这一步的起点 */
    state(time) {
      let st = init;
      for (let i = 0; i < steps.length; i++) {
        const any = steps[i] as unknown as {type: string};
        // 拖动边拖边生效：每帧把「这一步走到第几帧」交给 reducer，它自己算选到哪
        if (any.type === 'drag') {
          if (starts[i] > time) break;
          // 步内：走到第几帧就选到第几个。步末之后仍然执行一次，得到「全选」的终态
          const at = Math.min(time, endOf(i)) - starts[i];
          st = reduce(st, {...(steps[i] as unknown as A), dur: durs[i]}, at);
          continue;
        }
        if (starts[i] > time) break;
        if (BUILTIN.has(any.type)) continue;
        st = reduce(st, steps[i] as unknown as A, starts[i]);
      }
      return st;
    },

  };
}

// ── 内置三类的构造函数：场景里按顺序写，不用摆字段
export const pause = (frames: number, e: Common = {}) =>
  ({type: 'pause' as const, frames, ...e});

export const card = (text: string, frames: number, e: Common & {big?: boolean} = {}) =>
  ({type: 'card' as const, text, frames, ...e});

export const camera = (
  move: 'push' | 'pull' | 'pan',
  frames: number,
  e: Common & {amount?: number} = {},
) => ({type: 'camera' as const, move, frames, ...e});

/**
 * 纯点击：只演鼠标（走过去 → 悬停 → 按下），没有副作用。
 * 时长按段表算好写进 frames：带 dragTo 用拖动段表，否则用点击段表。
 * hoverClass / pressClass 给的是「被指到那个元素」的高亮类名，光标自己加。
 */
export const click = (
  target: string,
  e: Common & {dragTo?: string; hoverClass?: string; pressClass?: string} = {},
) => {
  const {dragTo, hoverClass, pressClass, ...rest} = e;
  return {
    type: 'click' as const,
    target,
    dragTo,
    hoverClass,
    pressClass,
    frames: dragTo ? dragSpans().total : clickSpans().total,
    ...rest,
  };
};

/**
 * 纯拖动：按住 from 拖到 to 再抬起，没有副作用。
 * 时长按拖动段表算好写进 frames。
 */
export const drag = (
  from: string,
  to: string,
  e: Common & {keys: string[]} = {keys: []},
) => ({
  type: 'drag' as const,
  from,
  to,
  frames: dragSpans().total,
  ...e,
});
