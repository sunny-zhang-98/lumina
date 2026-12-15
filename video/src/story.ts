// 场景编排：一条 Story 就是一张时刻表。
//
// 全片只有这一套时间轴。每一步说四件事：跑什么 action、走多久、字幕说什么、
// 鼠标点哪儿。帧由 dur 累加得出，不用手写 at —— 中间插一步不用重排后面所有帧；
// 每条之后自动留统一停顿（见 timing.ts），不用每处自己加。
//
// Story 不持有业务状态：它只是按时间把 action 依次喂给某台状态机的 reducer。
// 各状态机（contextActions / flowActions / modeActions / policyState…）互不影响，
// 需要同屏演两台状态机时，各自 makeStory 一条，各按各自的 time 取 state。

import {CLICK_SETTLE, HOLD_FRAMES} from './timing';
import type {SfxName} from './sfx';

export type Step<A> = {
  /** 这一步走多久（不含自动追回的停顿） */
  dur: number;
  /** 交给 reducer 的动作。不给就只是推进时间 + 换字幕 */
  action?: A;
  /** 鼠标要点谁：ClickCursor 用的 data-click 值 */
  target?: string;
  /** 拖动到谁（导航里按住往下拖那种） */
  dragTo?: string;
  /** 字幕，缺省沿用上一条 */
  note?: string;
  /**
   * action 延后几帧生效（相对这一步的起点）。
   * 缺省：有 target 就等 CLICK_SETTLE（鼠标走过去按下），否则立即生效。
   */
  delay?: number;
  /** 这一步的停顿，缺省用统一的 HOLD_FRAMES */
  hold?: number;
  /**
   * 光标在这个目标上多停几帧（悬停态别一闪而过）。
   * 只影响 ClickCursor 的段长，不影响 action 的生效帧。
   */
  cursorHold?: number;
  /**
   * 幕间字卡：这一段画面清空，只留一句大字居中。
   * 和字幕不是一回事 —— 字幕是画外音，跟着画面走；字卡是画面暂停。
   */
  interlude?: boolean;
  /**
   * 这一步配什么音效。不写就由 action.type 自动推（见 sfxTrack.ts）。
   * 写 `null` = 这一步明确不要声音。
   */
  sfx?: SfxName | null;
};

/** 鼠标脚本的一步，直接喂给 ClickCursor */
export type CursorStep = {
  from: number;
  duration: number;
  target: string;
  dragTo?: string;
};

export type Story<S, A> = {
  /** 总帧数 */
  frames: number;
  /** 原始步骤表 */
  steps: Step<A>[];
  /** 每一步的起始帧 */
  starts: number[];
  /** 帧 → 执行到这一刻的 state */
  state: (time: number) => S;
  /** 帧 → 当前字幕 */
  note: (time: number) => string;
  /** 帧 → 当前第几步 */
  index: (time: number) => number;
  /** 帧 → 当前这句字幕是从哪一帧开始说的（换字的那一帧） */
  noteStart: (time: number) => number;
  /** 鼠标脚本：凡带 target 的步骤，按同一套起点和延时算出 */
  cursor: () => CursorStep[];
};

/** action 的生效延时：有 target 就等鼠标按下 */
const delayOf = <A,>(s: Step<A>) =>
  s.delay ?? (s.target ? CLICK_SETTLE : 0);

export function makeStory<S, A>(
  init: S,
  reduce: (s: S, a: A, at: number) => S,
  steps: Step<A>[],
): Story<S, A> {
  const starts: number[] = [];
  let acc = 0;
  for (const s of steps) {
    starts.push(acc);
    // 每条之后都留停顿，让人看清刚才发生了什么。
    // 短动作（12 帧冒一条消息）本身就在抢时间，最多停和它一样长，否则整段会黏住。
    acc += s.dur + (s.hold ?? Math.min(HOLD_FRAMES, s.dur));
  }

  return {
    frames: acc,
    steps,
    starts,

    state(time) {
      let st = init;
      for (let i = 0; i < steps.length; i++) {
        const step = steps[i];
        if (!step.action) continue;
        const t = starts[i] + delayOf(step);
        if (t <= time) st = reduce(st, step.action, t);
      }
      return st;
    },

    note(time) {
      let text = '';
      for (let i = 0; i < steps.length; i++) {
        if (starts[i] > time) break;
        text = steps[i].note ?? text;
      }
      return text;
    },

    index(time) {
      let n = 0;
      for (let i = 0; i < steps.length; i++) {
        if (starts[i] > time) break;
        n = i;
      }
      return n;
    },

    /** 当前这句字幕是哪一帧开始说的。字幕淡入该按这个算，不能按 step 起点算 */
    noteStart(time) {
      let text = '';
      let at = 0;
      for (let i = 0; i < steps.length; i++) {
        if (starts[i] > time) break;
        const next = steps[i].note ?? text;
        if (next !== text) at = starts[i];
        text = next;
      }
      return at;
    },

    cursor() {
      return steps.flatMap((s, i) =>
        s.target
          ? [
              {
                from: starts[i],
                // 段长只说「鼠标在屏幕上走多久」，和 action 何时生效（delay）无关。
                // 混在一起的话，把 delay 拉长会让段也变长，按下和抬起全跟着漂。
                duration: CLICK_SETTLE + (s.cursorHold ?? 0),
                target: s.target,
                dragTo: s.dragTo,
              },
            ]
          : [],
      );
    },
  };
}
