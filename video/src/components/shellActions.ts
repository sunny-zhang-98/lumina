// 一张完整界面里的一次交互 —— 状态。
//
// 和别处一样：展示只认 state，state 只有一条路能变。
// 区别是这次的 state 描述的是「一张界面」，不是一个组件：
// 模式栏、流、消息、导航、上下文栈、裁决条，各占界面上一块地方。

export type ToolCall = {
  name: string;
  args: string;
  /** 过完策略的结论 */
  verdict?: string;
  /** 出生帧，组件拿它做淡入 */
  born?: number;
};

export type Msg = {
  id: string;
  role: 'user' | 'assistant';
  text: string;
  tool?: ToolCall;
  /** 出生帧，组件拿它做淡入 */
  born?: number;
};

export type ShellState = {
  /** 顶部模式栏当前选中的模式 */
  mode: string;
  /** 流走到第几格（0 开始） */
  flow: number;
  /** 中间的消息列表 */
  msgs: Msg[];
  /** 左侧导航有几条 */
  nav: number;
  /** 右上上下文栈里的块 */
  blocks: string[];
  /** 底部裁决条的一句话 */
  verdict: string;
};

export const EMPTY_SHELL: ShellState = {
  mode: '只读',
  flow: 0,
  msgs: [],
  nav: 0,
  blocks: [],
  verdict: '',
};

export type ShellAction =
  /** 切模式 */
  | {type: 'mode'; mode: string}
  /** 流往前走一格 */
  | {type: 'flow'; at: number}
  /** 消息列表里多一条 */
  | {type: 'msg'; msg: Msg}
  /** 左侧导航多一条索引 */
  | {type: 'nav'}
  /** 上下文栈多一块 */
  | {type: 'block'; name: string}
  /** 给某条消息挂上工具调用 */
  | {type: 'tool'; id: string; tool: ToolCall}
  /** 底部裁决条出结论 */
  | {type: 'verdict'; text: string};

export const reduce = (
  s: ShellState,
  a: ShellAction,
  at = 0,
): ShellState => {
  switch (a.type) {
    case 'mode':
      return {...s, mode: a.mode};

    case 'flow':
      return {...s, flow: a.at};

    case 'msg':
      return {...s, msgs: [...s.msgs, {...a.msg, born: at}]};

    case 'nav':
      return {...s, nav: s.nav + 1};

    case 'block':
      return {...s, blocks: [...s.blocks, a.name]};

    case 'tool':
      return {
        ...s,
        msgs: s.msgs.map((m) =>
          m.id === a.id ? {...m, tool: {...a.tool, born: at}} : m,
        ),
        verdict: a.tool.verdict ?? s.verdict,
      };

    case 'verdict':
      return {...s, verdict: a.text};
  }
};
