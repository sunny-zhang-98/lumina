import type {Mode, ModeState} from './ModeBar';
import {CLICK_SETTLE} from '../timing';

// 模���条 —— 状态机。同 contextActions / flowActions：
// 展示只认 state，state 只有一条路能变：执行 action。
//
// 模型很窄：模式 = 一个工具集，同一时刻只有一个在跑。
// 切换不动上下文，只把离开的那个挂上「缓存有效」。

export type ModeSeed = Omit<Mode, 'bornFrame' | 'activeAt' | 'idleAt' | 'cacheAt'>;

export type ModeAction =
  /** 加一张模式卡 */
  | {type: 'add'; mode: ModeSeed}
  /** 切到某个模式；已经在这个模式上就不动 */
  | {type: 'activate'; id: string};

export const EMPTY_MODES: ModeState = {modes: []};

export const reduce = (s: ModeState, a: ModeAction, at = 0): ModeState => {
  switch (a.type) {
    case 'add': {
      // 第一张卡自动就是激活态
      const first = s.active === undefined;
      const card: Mode = first
        ? {...a.mode, bornFrame: at, activeAt: at}
        : {...a.mode, bornFrame: at};
      return {
        ...s,
        modes: [...s.modes, card],
        active: s.active ?? a.mode.id,
        switchedAt: first ? at : s.switchedAt,
      };
    }

    case 'activate': {
      if (a.id === s.active) return s;
      if (!s.modes.some((m) => m.id === a.id)) return s;
      const prev = s.active;
      return {
        ...s,
        active: a.id,
        switchedAt: at,
        modes: s.modes.map((m) => {
          if (m.id === a.id) return {...m, activeAt: at};
          if (m.id === prev) return {...m, idleAt: at, cacheAt: at};
          return m;
        }),
      };
    }
  }
};

// ---------------------------------------------------------------- 时间轴

/** 带时间点的动作：at = 生效帧；target 是鼠标要点的 data-click 值 */
export type TimedModeAction = {
  at: number;
  action: ModeAction;
  target?: string;
};

/** 取 time 之前已生效的动作：带 target 的等鼠标按下那一帧 */
export const doneBy = (list: TimedModeAction[], time: number): TimedModeAction[] =>
  list.filter((e) => (e.target ? e.at + CLICK_SETTLE : e.at) <= time);

/** 从空状态依次执行 */
export const replay = (done: TimedModeAction[]): ModeState =>
  done.reduce((s, e) => reduce(s, e.action, e.at), EMPTY_MODES);
