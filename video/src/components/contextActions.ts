import type {
  ContextBlock,
  ContextMark,
  ContextTurn,
  MsgId,
  MsgMarks,
  TurnId,
  Windows,
} from './ContextCompare';
import {CLICK_SETTLE} from '../timing';
import {START_NODE, branchChain, nodeOf} from './flowGraph';

export {CLICK_SETTLE};

// 上下文手控 —— 状态机。
//
// 组件的展示只认 state。state 只有一条路能变：执行 action。
// 动画 = 按时间轴把 action 一条条喂进去（见 scenes/OpeningDemo.tsx）。
//
// 每个 action 对应真实 UI 里的一个操作，命名照抄前端的消息导航 / 标记按钮。
// 消息内容、id 都写在 action 里，进 state 前就定好。

// ---------------------------------------------------------------- 动作

export type Action =
  /** 开一轮：轮 id、序号、用户消息 id 和文本都在这里定好 */
  | {type: 'send'; id: TurnId; no: number; userId: MsgId; user: string}
  /** 一条助手消息：内容跟着动作进去，进 state 前就带好 id */
  | {type: 'reply'; turnId: TurnId; id: MsgId; block: ContextBlock}
  /**
   * 一轮里助手自己连续干活：读、改、跑、修，可能几百次工具调用。
   * 这里**不带内容** —— 只给次数和时长，画面用一条快速上滚的带子代替，
   * 让人感到「它自己干了很多」，而不是真把几百条消息画出来。
   */
  | {type: 'work'; turnId: TurnId; count: number; span: number}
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
  /** 消息导航列表开关。默认关：画面只留消息，讲导航时再打开 */
  | {type: 'nav'; on: boolean}
  /** 审核工具调用：确认执行 / 拒绝 */
  | {type: 'review'; id: MsgId; verdict: 'approve' | 'reject'}
  /** 输入区展开 / 收起。默认关：画面底下什么都不挂 */
  | {type: 'inputBar'; on: boolean}
  /** 输入框下面那行工具栏（思考 / 模式 / 模型 / 路径）。默认关，只有讲模式那段才开 */
  | {type: 'toolbar'; on: boolean}
  /** 策略弹窗：editor = 看这条限制的 Lua，pipeline = 看这次调用怎么被拦；null = 关掉 */
  | {type: 'policy'; on: 'editor' | 'pipeline' | null}
  /**
   * 流程当前停在哪个节点 —— 流程这一块只认这一个状态。
   * 界面按它的类型显示：user_talk 摆待选卡片，其它节点摆它那条分支还没走的链路
   */
  | {type: 'goto'; id: string}
  /** 沿链路往前推一格（等价于走到链上的下一个节点） */
  | {type: 'advance'}
  /** 点中一张待选卡：就是走到那个节点 */
  | {type: 'pickChoice'; id: string}
  /** 流程弹窗开 / 关（点流程行上那个编辑按钮） */
  | {type: 'flowModal'; on: boolean}
  /** 弹窗里的图开始横向滑动。只记起始帧，滑到哪由场景按帧算 */
  | {type: 'modalPan'};

/** 模式 = 工具集。同一时刻只有一个在跑，随时可切，且不导致上下文缓存失效 */
export type ModeId = 'req' | 'auto';

/** 模式清单：显示在输入框下面那行的「模式」按钮上 */
export const MODES: {id: ModeId; name: string}[] = [
  {id: 'req', name: '需求沟通'},
  {id: 'auto', name: 'Flow 相关功能自动开发'},
];

/** 流节点类型，同 api/flow.ts 的 StepType */
export type FlowStepType =
  | 'switch_mode'
  | 'scene'
  | 'send_command'
  | 'user_talk'
  | 'prune'
  | 'tool_call';

/**
 * 流程待选卡片，字段同前端 flowChoices（ChatView.vue）。
 * type 决定左边框颜色：switch_mode 紫 / scene 青 / send_command 绿 / prune 红。
 */
export type FlowChoice = {
  id: string;
  label: string;
  type: FlowStepType;
};

/** 链上的节点和待选卡片是同一个形状：都是一个流节点 */
export type FlowNode = FlowChoice;

// ---------------------------------------------------------------- 状态

export type ContextState = {
  turns: ContextTurn[];
  marks: MsgMarks;
  /**
   * 标记生效的帧。导航里「排除的一轮淡出」要靠它算动画进度 ——
   * 没有这个时间戳就只能瞬间消失。清除标记时一并删掉。
   */
  markAt: Record<MsgId, number>;
  windows: Windows;
  selectedKey?: TurnId;
  bulkKeys?: TurnId[];
  onlyInContext: boolean;
  /** 右侧消息导航是否显示。默认 false */
  nav: boolean;
  /** 工具调用的审核结果；没有条目 = 待确认 */
  reviews: Record<MsgId, 'approve' | 'reject'>;
  /** 要滚到的消息 id；undefined = 吸底 */
  scrollTo?: MsgId;
  /** 滚动开始的帧。组件按它算滑动进度，缺省 = 直接到位 */
  scrollAt?: number;
  /** 吸底：始终贴着最新一条。默认开，一滚就关，点箭头回来 */
  stick: boolean;
  /** 输入区是否展开。默认 false —— 讲到最后要接流程时才开 */
  inputBar: boolean;
  /** 输入框下面那行工具栏是否显示。默认 false —— 只有 ModeFlowDemo 开它 */
  toolbar: boolean;
  /** 策略弹窗开着哪个。undefined = 没开 */
  policy?: 'editor' | 'pipeline';
  /** 弹窗打开的那一帧 —— 流水线的 at 以它为基准 */
  policyAt?: number;
  /** 当前激活的模式。模式 = 工具集，同一时刻只有一个；没走 switch_mode 节点前没有 */
  mode?: ModeId;
  /** 流程当前停在哪个节点。默认在开始节点 —— 一进门就是它 */
  current: string;
  /** 每个节点「成为当前节点」的那一帧：链路一格一格亮、待选错开进场都靠它 */
  nodeAt: Record<string, number>;
  /** 流程弹窗是否打开。默认关 */
  flowModal: boolean;
  /** 弹窗里开始横向滑动的那一帧（起滑帧，滑多久由场景定） */
  modalPanAt?: number;
};

/** 空状态：没有任何消息，窗口两端都是 0（全部原文） */
export const EMPTY_STATE: ContextState = {
  turns: [],
  marks: {},
  markAt: {},
  windows: {from: 0, summarize: 0},
  selectedKey: undefined,
  bulkKeys: undefined,
  onlyInContext: false,
  nav: false,
  reviews: {},
  scrollTo: undefined,
  stick: true,
  inputBar: false,
  toolbar: false,
  current: START_NODE,
  nodeAt: {},
  flowModal: false,
};

// ---------------------------------------------------------------- 执行

/** 再点同一个标记 = 清除（照抄前端 toggleAction） */
const setMark = (marks: MsgMarks, id: MsgId, mark: ContextMark | null): MsgMarks => {
  const next = {...marks};
  if (!mark || next[id] === mark) delete next[id];
  else next[id] = mark;
  return next;
};

/** 改一条标记，同时记下生效帧（导航里淡出动画要用） */
const applyMark = (
  s: ContextState,
  id: MsgId,
  mark: ContextMark | null,
  at: number,
): Pick<ContextState, 'marks' | 'markAt'> => {
  const marks = setMark(s.marks, id, mark);
  const markAt = {...s.markAt};
  if (marks[id]) markAt[id] = at;
  else delete markAt[id];
  return {marks, markAt};
};

/** 走到某个节点。流程只认这一个状态，显示什么由节点类型决定；
 *  switch_mode 节点走到就切模式 —— 模式是流程切的，不是人点出来的 */
const goTo = (s: ContextState, id: string, at: number): ContextState => {
  const n = nodeOf(id);
  if (!n) return s;
  return {
    ...s,
    current: id,
    nodeAt: {...s.nodeAt, [id]: at},
    mode: n.type === 'switch_mode' && n.mode ? n.mode : s.mode,
  };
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

    case 'work': {
      return {
        ...s,
        turns: s.turns.map((t) =>
          t.id === a.turnId
            ? {...t, bulk: {count: a.count, from: at, to: at + a.span}}
            : t,
        ),
      };
    }

    case 'markTurn': {
      const t = s.turns.find((x) => x.id === a.turnId);
      if (!t) return s;
      return {...s, ...applyMark(s, t.userId, a.mark, at)};
    }

    case 'markMsg':
      return {...s, ...applyMark(s, a.id, a.mark, at)};

    case 'scroll':
      // scrollAt 记下滚动开始的帧：组件要按帧插值滑过去，不是瞬间跳
      return {...s, scrollTo: a.to, stick: false, scrollAt: at};

    case 'stick':
      return {...s, scrollTo: undefined, stick: true, scrollAt: undefined};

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
      let next = s;
      for (const k of keys) {
        const t = next.turns.find((x) => x.id === k);
        if (t) next = {...next, ...applyMark(next, t.userId, a.mark, at)};
      }
      // 标记落地就把选区清掉：按钮回到置灰、「已选 0 轮」，
      // 否则下一段还得手动取消选择
      return {...next, bulkKeys: undefined, selectedKey: undefined};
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

    case 'nav':
      return {...s, nav: a.on};

    case 'review':
      return {...s, reviews: {...s.reviews, [a.id]: a.verdict}};

    case 'inputBar':
      // 输入区一展开，流程从头开始：默认停在开始节点
      return a.on
        ? {...s, inputBar: true, current: START_NODE, nodeAt: {...s.nodeAt, [START_NODE]: at}}
        : {...s, inputBar: false};

    case 'toolbar':
      return {...s, toolbar: a.on};

    case 'policy':
      return {...s, policy: a.on ?? undefined, policyAt: at};

    case 'goto':
      return goTo(s, a.id, at);

    case 'pickChoice':
      // 点中待选卡 = 走到那个节点
      return goTo(s, a.id, at);

    case 'advance': {
      // 沿这条分支往前走一格；走到头就不动
      const chain = branchChain(s.current);
      const i = chain.findIndex((n) => n.id === s.current);
      const nx = chain[i + 1];
      return nx ? goTo(s, nx.id, at) : s;
    }

    case 'flowModal':
      return {...s, flowModal: a.on};

    case 'modalPan':
      return {...s, modalPanAt: at};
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
 * 鼠标从「开始移动」到「按下生效」要走的帧数（定义在 timing.ts，
 * 这里 re-export 保持老的引用路径可用）。
 */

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
  // 导航底部的批量标记条：bulk-keep / bulk-summarize / bulk-exclude。
  // 必须先认，不然 bulk-exclude 会被下面的后缀规则吃成 key:'bulk'
  if (t.startsWith('bulk-')) return {key: 'bulk', mark: t.slice(5) as ContextMark};
  const m = /-(keep|exclude|summarize)$/.exec(t);
  if (m) return {key: t.slice(0, m.index), mark: m[1] as ContextMark};
  if (t.startsWith('nav-')) return {key: t.slice(4)};
  return {key: undefined};
};
