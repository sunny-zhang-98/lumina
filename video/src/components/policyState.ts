// 工具策略 —— 统一状态。Board / Editor / Pipeline 三层共用这一份。
// 同 contextActions / flowActions：展示只认 state，state 只有一条路能变。
//
// 三层串成一条线：Board 点一行 → view 变 editor，编辑窗的子状态机就是 state.editor；
// 编辑完发一次调用 → view 变 pipeline，state.run 带上整条轨迹。
//
// 裁决语义照 src/agent/policy.rs::evaluate：
//   ① danger 全局跑，按 tool 匹配，任一 risky 记原因（内部 break，不阻断）
//   ② auto_run ? 黑名单（全票 pass）: 白名单（任一 pass）
//   ③ 合并：deny 直接拒；danger 命中则把 execute / ask 升级成危险询问
//
// 一次调用过链的动画不拆成几十个细碎 action：`run` 一次带上整条轨迹，
// 组件用 time 算出「走到第几步、这一步进行到几成」。

import {EMPTY_EDITOR} from './policyKinds';
import {reduce as reduceEditor} from './editorActions';
import type {EditorAction} from './editorActions';
import type {EditorState} from './policyKinds';
import {CLICK_SETTLE} from '../timing';

/** 总览里的一个工具 */
export type ToolCard = {
  tool: string;
  /** 一句话说明它干什么 */
  desc: string;
  /** 自动执行：true 走黑名单（全票 pass），false 走白名单（任一 pass） */
  autoRun: boolean;
  /** 挂的黑名单，顺序即执行顺序 */
  blacklist: string[];
  /** 挂的白名单，顺序即执行顺序 */
  whitelist: string[];
};

/** 总览：一个模式下的全部工具 + 全局危险检测 */
export type Board = {
  mode: string;
  /** 全局危险检测，不参与工具绑定 */
  danger: string[];
  tools: ToolCard[];
};

/** 一次工具调用 */
export type Call = {
  tool: string;
  /** 参数，展示用 */
  args: string;
  autoRun: boolean;
};

/** 链上的一条策略：名字 + 脚本摘要（一行） */
export type PolicyLine = {
  policy: string;
  snippet: string;
};

export type TraceStep =
  | {kind: 'enter'; at: number}
  | {kind: 'fork'; at: number; autoRun: boolean}
  | {
      kind: 'danger';
      at: number;
      policy: string;
      verdict: 'safe' | 'risky';
      reason?: string;
      /** 命中后不再往下找 */
      stop?: boolean;
    }
  | {
      kind: 'chain';
      at: number;
      side: 'blacklist' | 'whitelist';
      policy: string;
      verdict: 'pass' | 'ask' | 'deny';
      reason?: string;
      /** 这一条过了就不再往下走：白名单「任一 pass」 */
      stops?: boolean;
    }
  | {
      kind: 'merge';
      at: number;
      decision: 'execute' | 'ask' | 'deny';
      danger?: boolean;
      reason?: string;
    };

/** 一次完整的裁决记录 */
export type PolicyRun = {
  /** 这次 run 生效的帧，组件的所有 at 都以它同一套坐标 */
  at: number;
  call: Call;
  /** 完整计划：没走到的策略也要显示出来，观众才看得到「还有几条在后面」 */
  danger: PolicyLine[];
  chain: PolicyLine[];
  side: 'blacklist' | 'whitelist';
  steps: TraceStep[];
};

export type PolicyView = 'board' | 'editor' | 'pipeline';

export type PolicyState = {
  view: PolicyView;
  mode: string;
  /** 总览数据：Board 一次性灌进来 */
  board?: Board;
  /** 鼠标正扫到哪个工具 */
  focus?: string;
  /** 编辑窗的子状态机，跟 view 一起走 */
  editor: EditorState;
  run?: PolicyRun;
};

export type PolicyAction =
  /** 灌入总览：模式、工具表、全局危险检测 */
  | {type: 'load'; board: Board}
  /** 鼠标扫到某个工具（空串 = 移开） */
  | {type: 'focus'; tool: string}
  /** 编辑窗的动作，透传给子状态机；open 会把 view 切到 editor */
  | {type: 'edit'; action: EditorAction}
  /** 切视图：board → editor → pipeline */
  | {type: 'view'; view: PolicyView}
  /** 发起一次调用，轨迹一次给全；at 由 reduce 补 */
  | {type: 'run'; run: Omit<PolicyRun, 'at'>}
  /** 收回去，画面回到「等待调用」 */
  | {type: 'clear'};

export const EMPTY_POLICY: PolicyState = {
  view: 'board',
  mode: '',
  editor: EMPTY_EDITOR,
};

export const reduce = (
  s: PolicyState,
  a: PolicyAction,
  at = 0,
): PolicyState => {
  switch (a.type) {
    case 'load':
      return {...s, board: a.board, mode: a.board.mode};

    case 'focus':
      return {...s, focus: a.tool || undefined};

    case 'edit': {
      const editor = reduceEditor(s.editor, a.action, at);
      // 只有 open 会切视图；tab / cursor 这些留在当前视图
      return {
        ...s,
        editor,
        view: a.action.type === 'open' ? 'editor' : s.view,
      };
    }

    case 'view':
      // 进 pipeline 时自动收起上一次的轨迹，避免旧结果残留
      return {...s, view: a.view, run: a.view === 'pipeline' ? undefined : s.run};

    case 'run': {
      // steps 里的 at 一律相对这次 run 的起点：
      // 编排时不用先算「这段落在第几帧」，换顺序也不用重排轨迹。
      const steps = a.run.steps.map((st) => ({...st, at: st.at + at}));
      return {...s, view: 'pipeline', run: {...a.run, steps, at}};
    }

    case 'clear':
      return {...s, run: undefined};
  }
};

// ---------------------------------------------------------------- 时间轴

/** 带时间点的动作：at = 生效帧；target 是鼠标要点的 data-click 值 */
export type TimedPolicyAction = {
  at: number;
  action: PolicyAction;
  target?: string;
};

/** 取 time 之前已生效的动作：带 target 的等鼠标按下那一帧 */
export const doneBy = (
  list: TimedPolicyAction[],
  time: number,
): TimedPolicyAction[] =>
  list.filter((e) => (e.target ? e.at + CLICK_SETTLE : e.at) <= time);

/** 从空状态依次执行 */
export const replay = (done: TimedPolicyAction[]): PolicyState =>
  done.reduce((s, e) => reduce(s, e.action, e.at), EMPTY_POLICY);
