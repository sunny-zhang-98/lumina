import type {FlowNode, FlowState} from './FlowView';
import {CLICK_SETTLE} from '../timing';

// 流视图 —— 状态机。同 contextActions / contextStackActions：
// 展示只认 state，state 只有一条路能变：执行 action。
//
// 模型是一张图：节点自带坐标，边单独加，walk 沿边把光标挪过去。
// 分支 = 当前节点有多条出边，walk 到哪个就是选哪条；没走的边一直淡着不动。
// 循环 = 边指回上游节点，walk 照样能走。

/** 节点数据：时间和角标由 reduce 补 */
type NodeSeed = Omit<FlowNode, 'bornFrame' | 'deadFrame' | 'pin'>;

export type FlowAction =
  /** 加节点，坐标自己给 */
  | {type: 'add'; node: NodeSeed}
  /** 加边 */
  | {type: 'edge'; id: string; from: string; to: string}
  /** 从当前节点沿边走到 to；没有这条出边就不动 */
  | {type: 'walk'; to: string}
  /** 配置「默认给某个消息标记保留」 */
  | {type: 'pin'; id: string; text?: string}
  | {type: 'unpin'; id: string}
  /** 撤掉节点（连带它的边一起淡出） */
  | {type: 'drop'; ids: string[]};

export const EMPTY_FLOW: FlowState = {nodes: [], edges: []};

export const reduce = (s: FlowState, a: FlowAction, at = 0): FlowState => {
  switch (a.type) {
    case 'add': {
      const nodes = [...s.nodes, {...a.node, bornFrame: at}];
      // 第一个节点默认就是光标所在
      return {...s, nodes, current: s.current ?? a.node.id};
    }

    case 'edge':
      return {
        ...s,
        edges: [
          ...s.edges,
          {id: a.id, from: a.from, to: a.to, bornFrame: at},
        ],
      };

    case 'walk': {
      const i = s.edges.findIndex(
        (e) => e.from === s.current && e.to === a.to && e.walkedAt === undefined,
      );
      if (i < 0) return s;
      return {
        ...s,
        edges: s.edges.map((e, k) => (k === i ? {...e, walkedAt: at} : e)),
        current: a.to,
      };
    }

    case 'pin':
      return {
        ...s,
        nodes: s.nodes.map((n) =>
          n.id === a.id ? {...n, pin: {text: a.text ?? '默认保留', at}} : n,
        ),
      };

    case 'unpin':
      return {
        ...s,
        nodes: s.nodes.map((n) => (n.id === a.id ? {...n, pin: undefined} : n)),
      };

    case 'drop': {
      const hit = new Set(a.ids);
      return {
        ...s,
        nodes: s.nodes.map((n) =>
          hit.has(n.id) ? {...n, deadFrame: at} : n,
        ),
        edges: s.edges.map((e) =>
          hit.has(e.from) || hit.has(e.to) ? {...e, deadFrame: at} : e,
        ),
      };
    }
  }
};

// ---------------------------------------------------------------- 时间轴

/** 带时间点的动作：at = 生效帧；target 是鼠标要点的 data-click 值 */
export type TimedFlowAction = {
  at: number;
  action: FlowAction;
  target?: string;
};

/**
 * 取 time 之前已生效的动作。带 target 的等鼠标按下那一帧再生效，
 * 与 contextActions.doneBy 同义（那边绑了 TimedAction 类型，这里再写一遍）。
 */
export const doneBy = (flow: TimedFlowAction[], time: number): TimedFlowAction[] =>
  flow.filter((e) => (e.target ? e.at + CLICK_SETTLE : e.at) <= time);

/** 从空状态依次执行 */
export const replay = (done: TimedFlowAction[]): FlowState =>
  done.reduce((s, e) => reduce(s, e.action, e.at), EMPTY_FLOW);
