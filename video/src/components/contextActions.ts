import type {
  ContextBlock,
  ContextMark,
  ContextTurn,
  MsgId,
  MsgMarks,
  TurnId,
  Windows,
} from './ContextCompare';

// 上下文手控 —— 状态机。
//
// 组件的展示只认 state。state 只有一条路能变：执行 action。
// 动画 = 按时间轴把 action 一条条喂进去（见 scenes/ContextDemo.tsx）。
//
// 每个 action 对应真实 UI 里的一个操作，命名照抄前端的消息导航 / 标记按钮。
// 消息内容、id 都写在 action 里，进 state 前就定好。

// ---------------------------------------------------------------- 动作

export type Action =
  /** 开一轮：轮 id、序号、用户消息 id 和文本都在这里定好 */
  | {type: 'send'; id: TurnId; no: number; userId: MsgId; user: string}
  /** 一条助手消息：内容跟着动作进去，进 state 前就带好 id */
  | {type: 'reply'; turnId: TurnId; id: MsgId; block: ContextBlock}
  /** 标记一整轮（作用于该轮的用户消息）。mark 传 null 或与当前相同 = 清除 */
  | {type: 'markTurn'; turnId: TurnId; mark: ContextMark | null}
  /** 标记单条消息 */
  | {type: 'markMsg'; id: MsgId; mark: ContextMark | null}
  /** 滚到某条消息（会取消吸底） */
  | {type: 'scroll'; to: MsgId}
  /** 恢复吸底：始终停在最新一条后面 */
  | {type: 'stick'}
  /** 导航里选中一轮；null = 取消选择 */
  | {type: 'select'; key: TurnId | null}
  /** 导航里拖动多选 */
  | {type: 'dragSelect'; keys: TurnId[]}
  /** 导航底部的批量标记，作用于选中的轮 */
  | {type: 'bulk'; mark: ContextMark; keys?: TurnId[]}
  /** 「排除至此」：窗口前移到指定轮（含） */
  | {type: 'windowFrom'; turnId: TurnId}
  /** 「简写至此」：简写窗口后移到指定轮（含） */
  | {type: 'windowSummarize'; turnId: TurnId}
  /** 「渲染视图」开关 */
  | {type: 'render'; on: boolean}
  /** 审核工具调用：确认执行 / 拒绝 */
  | {type: 'review'; id: MsgId; verdict: 'approve' | 'reject'};

// ---------------------------------------------------------------- 状态

export type ContextState = {
  turns: ContextTurn[];
  marks: MsgMarks;
  windows: Windows;
  selectedKey?: TurnId;
  bulkKeys?: TurnId[];
  onlyInContext: boolean;
  /** 工具调用的审核结果；没有条目 = 待确认 */
  reviews: Record<MsgId, 'approve' | 'reject'>;
  /** 要滚到的消息 id；undefined = 吸底 */
  scrollTo?: MsgId;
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
const setMark = (marks: MsgMarks, id: MsgId, mark: ContextMark | null): MsgMarks => {
  const next = {...marks};
  if (!mark || next[id] === mark) delete next[id];
  else next[id] = mark;
  return next;
};

export const reduce = (s: ContextState, a: Action, at = 0): ContextState => {
  switch (a.type) {
    case 'send':
      return {
        ...s,
        turns: [
          ...s.turns,
          {id: a.id, no: a.no, userId: a.userId, user: a.user, bornFrame: at, replies: []},
        ],
      };

    case 'reply': {
      return {
        ...s,
        turns: s.turns.map((t) =>
          t.id === a.turnId
            ? {...t, replies: [...t.replies, {id: a.id, block: a.block, bornFrame: at}]}
            : t,
        ),
      };
    }

    case 'markTurn': {
      const t = s.turns.find((x) => x.id === a.turnId);
      if (!t) return s;
      return {...s, marks: setMark(s.marks, t.userId, a.mark)};
    }

    case 'markMsg':
      return {...s, marks: setMark(s.marks, a.id, a.mark)};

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
      // 作用对象：显式给的 keys > 拖动多选 > 单选。key 是轮 id，落到该轮用户消息上
      const keys = a.keys ?? s.bulkKeys ?? (s.selectedKey ? [s.selectedKey] : []);
      let marks = s.marks;
      for (const k of keys) {
        const t = s.turns.find((x) => x.id === k);
        if (t) marks = setMark(marks, t.userId, a.mark);
      }
      return {...s, marks};
    }

    case 'windowFrom': {
      const t = s.turns.find((x) => x.id === a.turnId);
      if (!t) return s;
      return {...s, windows: {...s.windows, from: t.no}};
    }

    case 'windowSummarize': {
      const t = s.turns.find((x) => x.id === a.turnId);
      if (!t) return s;
      return {...s, windows: {...s.windows, summarize: t.no}};
    }

    case 'render':
      return {...s, onlyInContext: a.on};

    case 'review':
      return {...s, reviews: {...s.reviews, [a.id]: a.verdict}};
  }
};

/** 从空状态依次执行。消息的出生帧 = 它进来那一刻动作的 at */
export const replay = (done: TimedAction[]): ContextState =>
  done.reduce((s, e) => reduce(s, e.action, e.at), EMPTY_STATE);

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

/** `a4-0-exclude` → {key:'a4-0', mark:'exclude'}；`nav-t6` → {key:'t6'}；其它 → undefined */
export const parseTarget = (t?: string): {key?: string; mark?: ContextMark} | undefined => {
  if (!t) return undefined;
  const m = /-(keep|exclude|summarize)$/.exec(t);
  if (m) return {key: t.slice(0, m.index), mark: m[1] as ContextMark};
  if (t.startsWith('nav-')) return {key: t.slice(4)};
  return {key: undefined};
};
