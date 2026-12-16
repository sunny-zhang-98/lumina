import type {
  ContextBlock,
  ContextMark,
  ContextTurn,
  MsgId,
  MsgMarks,
  TurnId,
  Windows,
} from './ContextCompare';
import {START_NODE, branchChain, nodeOf} from './flowGraph';

// ---------------------------------------------------------------- 处置判定（本地一份）
//
// 这里**不能**从 ./ContextCompare 引 turnDisposition ——
// ContextCompare.tsx 反过来又 import 本文件的 parseTarget / ContextState，
// 形成循环依赖，模块初始化时会炸
// `Cannot access 'turnDisposition' before initialization`。
//
// 所以这段纯函数在本文件留一份。口径和 ContextCompare.tsx 里那份逐字一致，
// 改一边记得同步另一边（都是纯函数，没有任何依赖）。

/** 一轮的默认处置（无手动标记时）：≤from 排除，≤summarize 简写，其余原文 */
const winDisposition = (no: number, w: Windows): 'exclude' | 'brief' | 'keep' =>
  no <= w.from ? 'exclude' : no <= w.summarize ? 'brief' : 'keep';

/** 一轮的处置：只看锚点标记，没标记走窗口 */
const turnDisposition = (
  anchorMark: ContextMark | undefined,
  no: number,
  w: Windows,
): 'keep' | 'exclude' | 'brief' => {
  switch (anchorMark) {
    case 'keep':
      return 'keep';
    case 'exclude':
      return 'exclude';
    case 'summarize':
      return 'brief';
    default:
      return winDisposition(no, w);
  }
};

// ---------------------------------------------------------------- 上下文用量
//
// 全片只有这一处算「上下文现在还占多少」。
//
// 口径：
//   · 默认按各轮的处置（disposition）算：原文 = 全文估算，简写 = 只算简写产物，
//     排除 = 0
//   · 助手连续干活（work）按调用次数单独计，每条工具调用算 TOKENS_PER_CALL
//   · 数值是「估算」不是真实 tokenizer，视频只要量级对、变化可见
//
// 口径函数纯函数、只看 state，画面那一层按帧调它就能得到数字。

/** 一条工具调用的估算 token */
export const TOKENS_PER_CALL = 190;
/** 一轮的固定开销（指令头 / 角色标记之类） */
export const TOKENS_PER_TURN = 60;
/** 简写产物的体量比：压成一行后大约是原文的 12% */
export const BRIEF_RATIO = 0.12;

/** 一轮的估算 token。处置变了数字就在这两者之间跳（keep 也按原文算） */
export const turnTokens = (
  t: ContextTurn,
  marks: MsgMarks,
  w: Windows,
): {kind: 'original' | 'brief' | 'exclude'; tokens: number} => {
  const kind = turnDisposition(marks[t.userId], t.no, w);
  if (kind === 'exclude') return {kind, tokens: 0};
  if (kind === 'brief') return {kind, tokens: tokensOfTurn(t) * BRIEF_RATIO};
  return {kind: 'original', tokens: tokensOfTurn(t)};
};

/** 文本按字数估 token：中文一字约 3、英文按字符算 */
export const tokensOfText = (s: string): number => s.length * 3;

/** 一轮自身的 token（原文口径，不含 work 的调用） */
export const tokensOfTurn = (t: ContextTurn): number =>
  tokensOfText(t.user) + t.replies.length * 240 + TOKENS_PER_TURN;

/**
 * 全片唯一的「上下文用量」口径。
 *
 *   total = 各轮当前处置的估算 token 之和
 *         + 助手连续干活（work）按已跑完的调用次数折算
 *
 * 排除的轮是 0：这就是「点排除，数字掉下去」的来源。
 * 简写的轮只剩简写产物那一点：掉得比排除少，但同样看得见。
 * time 给了就按「跑到哪一帧」折算 work 的调用次数，不给就按跑完算。
 */
export const contextUsage = (
  state: Pick<ContextState, 'turns' | 'marks' | 'windows'>,
  time = Number.POSITIVE_INFINITY,
): {total: number; saved: number} => {
  let total = 0;
  let saved = 0;

  for (const t of state.turns) {
    const {kind, tokens} = turnTokens(t, state.marks, state.windows);
    const full = tokensOfTurn(t);
    total += tokens;
    saved += Math.max(0, full - tokens);

    // —— 助手连续干活（work）那一大坨
    //
    // bulk 不在 replies 里（它只是「跑了多少次」的数字），turnTokens 看不到它，
    // 所以处置必须在这儿再判一次：排除 = 0，简写 = 只剩简写产物那 12%，
    // 否则点了简写/排除，这 26k 一动不动 —— 数字就不掉。
    if (t.bulk) {
      const p = Math.min(
        1,
        Math.max(0, (time - t.bulk.from) / Math.max(1, t.bulk.to - t.bulk.from)),
      );
      const calls = Math.round(t.bulk.count * p);
      const done = calls * TOKENS_PER_CALL;
      const rest = (t.bulk.count - calls) * TOKENS_PER_CALL;
      if (kind === 'exclude') {
        // 整轮不进上下文：已经跑过的也归到「省下的」里
        saved += done + rest;
      } else if (kind === 'brief') {
        // 整轮压成一行：调用清单留个 12%
        total += done * BRIEF_RATIO;
        saved += done * (1 - BRIEF_RATIO) + rest;
      } else {
        total += done;
        saved += rest;
      }
    }
  }

  return {total, saved};
};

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
  /** 用户在输入框里逐字打一条消息。不改消息列表，只喂输入框的打字机 */
  | {type: 'typing'; user: string}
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
  /** 导航里拖动多选：拖的过程中每帧来一次，按走到第几帧决定选到第几个 */
  | {type: 'drag'; keys: TurnId[]; dur: number}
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
  | {type: 'modalPan'}
  /**
   * 字幕：画面下方的一句话。**不进 state**（不改任何东西），
   * 但它是时间线上的一步 —— 自己占满 frames，走完才轮到下一步。
   * 这样它就不会被后面的镜头动作盖掉。
   */
  | {type: 'caption'; text: string};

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
  /** 输入框正在打的一条消息：text 是全文，at 是开始打的帧。打完 send 就清掉 */
  typing?: {text: string; at: number};
  /** 输入框下面那行工具栏是否显示。默认 false —— 只有 ModeFlowDemo 开它 */
  toolbar: boolean;
  /** 策略弹窗开着哪个。undefined = 没开 */
  policy?: 'editor' | 'pipeline';
  /** 弹窗打开的那一帧 —— 流水线的 at 以它为基准 */
  policyAt?: number;
  /** 当前激活的模式。模式 = 工具集，同一时刻只有一个；没走 switch_mode 节点前没有 */
  mode?: ModeId;
  /** 上一个模式：刚切模式那会儿，上飘淡出要画旧名字 */
  modePrev?: ModeId;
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
  const cut = n.type === 'switch_mode' && n.mode && n.mode !== s.mode;
  return {
    ...s,
    current: id,
    nodeAt: {...s.nodeAt, [id]: at},
    mode: n.type === 'switch_mode' && n.mode ? n.mode : s.mode,
    // 刚被切掉的那个模式：上飘淡出要给旧名字
    modePrev: cut ? s.mode : s.modePrev,
  };
};

export const reduce = (s: ContextState, a: Action, at = 0): ContextState => {
  switch (a.type) {
    case 'send':
      return {
        ...s,
        typing: undefined,
        turns: [
          ...s.turns,
          {id: a.id, no: a.no, userId: a.userId, user: a.user, bornFrame: at, replies: []},
        ],
      };

    case 'typing':
      // 只记「正在打哪条、从哪帧开始」，消息列表等 send 才动
      return {...s, typing: {text: a.user, at}};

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

    case 'drag':
      // keys 是这一帧扫到的行（由场景按光标位置算好）；
      // 每帧一次 reduce，所以就是「选中了几个写几个」
      return {...s, bulkKeys: [...a.keys]};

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
      // 沿这条分支往前走一格；走到头（末端节点没有出边）
      // 就**自动回到开始节点** —— 这是引擎行为，图上不画回边
      const chain = branchChain(s.current);
      const i = chain.findIndex((n) => n.id === s.current);
      const nx = chain[i + 1];
      if (nx) return goTo(s, nx.id, at);
      // 回到开始节点：nodeAt 覆盖成新帧，待选卡片跟着重新错开进场
      return goTo(s, START_NODE, at);
    }

    case 'flowModal':
      return {...s, flowModal: a.on};

    case 'modalPan':
      return {...s, modalPanAt: at};

    // 字幕不改 state：它只是时间线上的一段，画面由场景按帧画
    case 'caption':
      return s;
  }
};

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
