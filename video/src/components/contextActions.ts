import {
  type ContextMark,
  type ContextTurn,
  type MsgKey,
  type MsgMarks,
  type Windows,
} from './ContextCompare';

// 上下文手控 —— 状态机。
//
// 组件的展示只认 state。state 只有一条路能变：执行 action。
// 动画 = 按时间轴把 action 一条条喂进去（见 scenes/ContextDemo.tsx）。
//
// 每个 action 对应真实 UI 里的一个操作，命名照抄前端的消息导航 / 标记按钮。
// 消息内容统一放在 msgs 里，action 只决定「哪条消息、什么时刻到达」。

// ---------------------------------------------------------------- 动作

export type Action =
  /** 用户发送：第 no 轮出现（内容从 msgs 取） */
  | {type: 'send'; no: number}
  /** 助手回复：把第 no 轮的下 count 条回复放出来（默认 1 条） */
  | {type: 'reply'; no: number; count?: number}
  /** 标记一整轮（作用于该轮的用户锚点）。mark 传 null 或与当前相同 = 清除 */
  | {type: 'markTurn'; turn: number; mark: ContextMark | null}
  /** 标记单条消息（助手块），同上 */
  | {type: 'markMsg'; key: MsgKey; mark: ContextMark | null}
  /** 滚到某条消息（会取消吸底） */
  | {type: 'scroll'; to: MsgKey}
  /** 恢复吸底：始终停在最新一条后面 */
  | {type: 'stick'}
  /** 导航里选中一轮；null = 取消选择 */
  | {type: 'select'; key: MsgKey | null}
  /** 导航里拖动多选 */
  | {type: 'dragSelect'; keys: MsgKey[]}
  /** 导航底部的批量标记，作用于选中的轮 */
  | {type: 'bulk'; mark: ContextMark; keys?: MsgKey[]}
  /** 「排除至此」：窗口前移 */
  | {type: 'windowFrom'; turn: number}
  /** 「简写至此」：简写窗口后移 */
  | {type: 'windowSummarize'; turn: number}
  /** 「渲染视图」开关 */
  | {type: 'render'; on: boolean}
  /** 审核工具调用：确认执行 / 拒绝 */
  | {type: 'review'; key: MsgKey; verdict: 'approve' | 'reject'};

// ---------------------------------------------------------------- 状态

export type ContextState = {
  turns: ContextTurn[];
  marks: MsgMarks;
  windows: Windows;
  selectedKey?: MsgKey;
  bulkKeys?: MsgKey[];
  onlyInContext: boolean;
  /** 工具调用的审核结果；没有条目 = 待确认 */
  reviews: Record<MsgKey, 'approve' | 'reject'>;
  /** 要滚到的消息键；undefined = 吸底 */
  scrollTo?: MsgKey;
  /** 吸底：始终贴着最新一条。默认开，一滚就关，点箭头回来 */
  stick: boolean;
};

/** 空状态：没有任何消息，窗口两端都是 0（全部原文） */
export const EMPTY_STATE: ContextState = {
  turns: [],
  marks: {},
  windows: {from: 0, summarize: 0},
  selectedKey: undefined,
  bulkKeys: undefined,
  onlyInContext: false,
  reviews: {},
  scrollTo: undefined,
  stick: true,
};

// ---------------------------------------------------------------- 执行

/** 再点同一个标记 = 清除（照抄前端 toggleAction） */
const setMark = (marks: MsgMarks, key: MsgKey, mark: ContextMark | null): MsgMarks => {
  const next = {...marks};
  if (!mark || next[key] === mark) delete next[key];
  else next[key] = mark;
  return next;
};

export const reduce = (msgs: ContextTurn[], s: ContextState, a: Action): ContextState => {
  switch (a.type) {
    case 'send': {
      const src = msgs.find((m) => m.no === a.no);
      if (!src) return s;
      return {...s, turns: [...s.turns, {no: src.no, user: src.user, replies: []}]};
    }

    case 'reply': {
      const src = msgs.find((m) => m.no === a.no);
      if (!src) return s;
      const n = a.count ?? 1;
      return {
        ...s,
        turns: s.turns.map((t) => {
          if (t.no !== a.no) return t;
          const from = t.replies.length;
          return {...t, replies: [...t.replies, ...src.replies.slice(from, from + n)]};
        }),
      };
    }

    case 'markTurn':
      return {...s, marks: setMark(s.marks, `u${a.turn}`, a.mark)};

    case 'markMsg':
      return {...s, marks: setMark(s.marks, a.key, a.mark)};

    case 'scroll':
      return {...s, scrollTo: a.to, stick: false};

    case 'stick':
      return {...s, scrollTo: undefined, stick: true};

    case 'select':
      return {
        ...s,
        selectedKey: a.key ?? undefined,
        // 取消选择时一并清掉多选高亮
        bulkKeys: a.key ? s.bulkKeys : undefined,
      };

    case 'dragSelect':
      return {...s, bulkKeys: [...a.keys]};

    case 'bulk': {
      // 作用对象：显式给的 keys > 拖动多选 > 单选
      const keys = a.keys ?? s.bulkKeys ?? (s.selectedKey ? [s.selectedKey] : []);
      let marks = s.marks;
      for (const k of keys) marks = setMark(marks, k, a.mark);
      return {...s, marks};
    }

    case 'windowFrom':
      return {...s, windows: {...s.windows, from: a.turn}};

    case 'windowSummarize':
      return {...s, windows: {...s.windows, summarize: a.turn}};

    case 'render':
      return {...s, onlyInContext: a.on};

    case 'review':
      return {...s, reviews: {...s.reviews, [a.key]: a.verdict}};
  }
};

/** 从空状态依次执行：msgs 提供内容，actions 只提供顺序 */
export const replay = (msgs: ContextTurn[], actions: Action[]): ContextState =>
  actions.reduce((s, a) => reduce(msgs, s, a), EMPTY_STATE);

// ---------------------------------------------------------------- 时间轴

/** 带时间点的动作：at = 生效帧；target / dragTo 是鼠标要点的 data-click 值 */
export type TimedAction = {
  at: number;
  action: Action;
  target?: string;
  dragTo?: string;
};

/**
 * 鼠标从「开始移动」到「按下生效」要走的帧数，与 ClickCursor 的
 * MOVE_B(42) / PRESS_B(54) 对齐。改那边记得同步这里。
 */
export const CLICK_SETTLE = 54;

/**
 * 取 time 之前已生效的动作。前缀切片，所以跳帧、倒放都正确。
 *
 * 带 target 的动作要等到鼠标按下那一帧才生效 —— 否则按钮会先被点掉，
 * 鼠标飞过去时目标已经不在 DOM 里，动画直接僵住。
 */
export const doneBy = (flow: TimedAction[], time: number): TimedAction[] =>
  flow.filter((e) => (e.target ? e.at + CLICK_SETTLE : e.at) <= time);

/**
 * 每条消息的出生帧：用户消息看 send，助手消息看 reply 的先后次序。
 * 用来算淡入进度，不写进 state —— 只依赖 time，随便怎么跳帧都对。
 */
export const bornFrames = (flow: TimedAction[]): Record<MsgKey, number> => {
  const born: Record<MsgKey, number> = {};
  const counts: Record<number, number> = {};
  for (const e of flow) {
    const a = e.action;
    if (a.type === 'send') born[`u${a.no}`] = e.at;
    if (a.type === 'reply') {
      const from = counts[a.no] ?? 0;
      const n = a.count ?? 1;
      for (let i = 0; i < n; i++) born[`a${a.no}-${from + i}`] = e.at + i * 5;
      counts[a.no] = from + n;
    }
  }
  return born;
};

/** `u3-exclude` → {key:'u3', mark:'exclude'}；`nav-u5` → {key:'u5'}；其它 → undefined */
export const parseTarget = (t?: string): {key?: MsgKey; mark?: ContextMark} | undefined => {
  if (!t) return undefined;
  const m = /-(keep|exclude|summarize)$/.exec(t);
  if (m) return {key: t.slice(0, m.index), mark: m[1] as ContextMark};
  if (t.startsWith('nav-')) return {key: t.slice(4)};
  return {key: undefined};
};
