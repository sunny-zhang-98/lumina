// 这条流长什么样 —— 节点 + 连线 + 坐标，只此一份。
//
// 演示里走的那条线，和弹窗里看到的是同一张图：改这里，两边一起变。
// 布局全部从左到右排成一行：一列一个节点；只有开始节点那几条分支才占其它行。
// 一行排下来比弹窗宽，弹窗里靠横向滑动看全。
// 坐标是世界单位（画布 GRAPH_W × GRAPH_H）。

import type {FlowChoice, FlowStepType, ModeId} from './contextActions';

export type GraphNode = {
  id: string;
  type: FlowStepType;
  /** switch_mode 节点切到哪个模式。走到这个节点就自动切，不是人点出来的 */
  mode?: ModeId;
  /** 卡片第一行：节点名（真实里的 title） */
  title: string;
  /** 卡片第二行（真实里的 .flow-preview）：发指令是 content，调工具是工具名 */
  preview: string;
  x: number;
  y: number;
};

export type GraphEdge = {from: string; to: string};

/** 画布尺寸（世界单位）。一行排下来比弹窗宽，靠横向滑动看全 */
export const GRAPH_W = 7000;
export const GRAPH_H = 760;

/** 流程的入口：一开门停在这儿（它是 user_talk，出场就摆待选） */
export const START_NODE = 'u0';

/** 节点卡片尺寸：宽 480 —— 标题必须一行放得下；高 96 = 两行字（标题 + 预览） */
export const NODE_W = 480;
export const NODE_H = 96;

/**
 * 一列一列往右走。列距 720（原 600 × 1.2）；
 * 行距 116 = 节点高 96 + 空档 20 —— 六行才装得下，间隙压到最小。
 */
const colX = (i: number) => 20 + i * 720;
const rowY = (i: number) => 60 + i * 116;

/**
 * 节点表。开始节点是 user_talk，六条去路都从它出发：
 *   第一行 —— 五个连续指令 → git 检查 → 构建 → 测试 → 最终总结
 *   第二、三、四行 —— 载入 Flow / Agent / Setting 上下文 → 改对应的功能
 *   第五行 —— 四个常用指令：口语化表达 / 重新思考 / 总结 / 调查
 *   第六行 —— 总结这一轮 → 清理消息（删除窗口拉近到 20 轮前）
 */
export const FLOW_NODES: GraphNode[] = [
  {id: 'u0', type: 'user_talk', title: '开始', preview: '', x: colX(0), y: rowY(0)},

  // ── 五个连续指令：第 1 镜第⑤段那五条
  {
    id: 's1',
    type: 'send_command',
    title: '改了哪些文件',
    preview: '改了哪些文件？',
    x: colX(1),
    y: rowY(0),
  },
  {
    id: 's2',
    type: 'send_command',
    title: '遇到什么问题',
    preview: '过程中遇到什么问题？',
    x: colX(2),
    y: rowY(0),
  },
  {
    id: 's3',
    type: 'send_command',
    title: '关键决策点',
    preview: '关键决策点有哪些？',
    x: colX(3),
    y: rowY(0),
  },
  {
    id: 's4',
    type: 'send_command',
    title: '写了多少代码',
    preview: '总共写了多少代码？',
    x: colX(4),
    y: rowY(0),
  },
  {
    id: 's5',
    type: 'send_command',
    title: '还有什么没做完',
    preview: '还有什么没做完？',
    x: colX(5),
    y: rowY(0),
  },

  // ── 三个工具节点：到点就跑，不问人
  {
    id: 't6',
    type: 'tool_call',
    title: 'git 检查修改文件',
    preview: 'fs_run_command',
    x: colX(6),
    y: rowY(0),
  },
  {
    id: 't7',
    type: 'tool_call',
    title: '执行构建',
    preview: 'fs_run_command',
    x: colX(7),
    y: rowY(0),
  },
  {
    id: 't8',
    type: 'tool_call',
    title: '执行测试',
    preview: 'fs_run_command',
    x: colX(8),
    y: rowY(0),
  },

  {
    id: 's9',
    type: 'send_command',
    title: '最终总结',
    preview: '把这次改动收个尾',
    x: colX(9),
    y: rowY(0),
  },

  // ── 三条去路：挂在开始节点上，每条都是「载入上下文 → 动手改」
  // 和主链共用列，只是各占一行
  {
    id: 't11a',
    type: 'tool_call',
    title: '载入 Flow 上下文',
    preview: 'fs_read_file',
    x: colX(1),
    y: rowY(1),
  },
  {
    id: 't11b',
    type: 'tool_call',
    title: '载入 Agent 上下文',
    preview: 'fs_read_file',
    x: colX(1),
    y: rowY(2),
  },
  {
    id: 't11c',
    type: 'tool_call',
    title: '载入 Setting 上下文',
    preview: 'fs_read_file',
    x: colX(1),
    y: rowY(3),
  },

  // ── 模式切换这条分支：读上下文 → 切只读 → 需求沟通 → 确认 → 清理 → 切开发 → 动手改
  {
    id: 'm1',
    type: 'switch_mode',
    mode: 'req',
    title: '切到需求沟通',
    preview: '需求沟通 · 只读',
    x: colX(2),
    y: rowY(1),
  },
  {
    id: 'm2',
    type: 'user_talk',
    title: '需求沟通',
    preview: '',
    x: colX(3),
    y: rowY(1),
  },
  {
    id: 'm3',
    type: 'send_command',
    title: '确认需求',
    preview: '需求已确认，开始开发',
    x: colX(4),
    y: rowY(1),
  },
  {
    id: 'm4',
    type: 'prune',
    title: '清理过程信息',
    preview: '删除窗口拉近到本轮对话位置',
    x: colX(5),
    y: rowY(1),
  },
  {
    id: 'm5',
    type: 'switch_mode',
    mode: 'auto',
    title: '切到自动开发',
    preview: 'Flow 相关功能自动开发',
    x: colX(6),
    y: rowY(1),
  },
  {
    id: 's12a',
    type: 'send_command',
    title: '修改 Flow 相关功能',
    preview: '按载入的文档改',
    x: colX(7),
    y: rowY(1),
  },
  {
    id: 's12b',
    type: 'send_command',
    title: '修改 Agent 相关功能',
    preview: '按载入的文档改',
    x: colX(2),
    y: rowY(2),
  },
  {
    id: 's12c',
    type: 'send_command',
    title: '修改 Setting 相关功能',
    preview: '按载入的文档改',
    x: colX(2),
    y: rowY(3),
  },

  // ── 常用指令：用户节点后面能挂 N 个 —— 定义一次，随时用
  {
    id: 'i1',
    type: 'send_command',
    title: '口语化表达',
    preview: '说人话',
    x: colX(1),
    y: rowY(4),
  },
  {
    id: 'i2',
    type: 'send_command',
    title: '重新思考',
    preview: '再想一遍刚才那步',
    x: colX(2),
    y: rowY(4),
  },
  {
    id: 'i3',
    type: 'send_command',
    title: '总结',
    preview: '把这段收一收',
    x: colX(3),
    y: rowY(4),
  },
  {
    id: 'i4',
    type: 'send_command',
    title: '调查',
    preview: '去查一下',
    x: colX(4),
    y: rowY(4),
  },

  // ── 总结 + 清理：把删除窗口拉近到 20 轮会话前
  {
    id: 'p1',
    type: 'send_command',
    title: '总结这一轮',
    preview: '干了什么、留下什么',
    x: colX(1),
    y: rowY(5),
  },
  {
    id: 'p2',
    type: 'prune',
    title: '清理消息',
    preview: '删除窗口拉近到 20 轮会话前',
    x: colX(2),
    y: rowY(5),
  },
];

/** 连线：node.next 展平成边表，方向一律从左到右 */
export const FLOW_EDGES: GraphEdge[] = [
  // 开始节点六条去路
  {from: 'u0', to: 's1'},
  {from: 'u0', to: 't11a'},
  {from: 'u0', to: 't11b'},
  {from: 'u0', to: 't11c'},
  // 主链
  {from: 's1', to: 's2'},
  {from: 's2', to: 's3'},
  {from: 's3', to: 's4'},
  {from: 's4', to: 's5'},
  {from: 's5', to: 't6'},
  {from: 't6', to: 't7'},
  {from: 't7', to: 't8'},
  {from: 't8', to: 's9'},
  // 三条分支
  {from: 't11a', to: 'm1'},
  {from: 'm1', to: 'm2'},
  {from: 'm2', to: 'm3'},
  {from: 'm3', to: 'm4'},
  {from: 'm4', to: 'm5'},
  {from: 'm5', to: 's12a'},
  {from: 't11b', to: 's12b'},
  {from: 't11c', to: 's12c'},
  // 常用指令
  {from: 'u0', to: 'i1'},
  {from: 'i1', to: 'i2'},
  {from: 'i2', to: 'i3'},
  {from: 'i3', to: 'i4'},
  // 总结 + 清理
  {from: 'u0', to: 'p1'},
  {from: 'p1', to: 'p2'},
];

// ---------------------------------------------------------------- 从图里查现状
//
// 界面上显示什么，只由「当前在哪个节点」决定：
//   当前是 user_talk → 出边就是待选卡片
//   当前不是 user_talk → 它所在那条分支还没走的链路
// 图和界面同一份数据，不会各说各话。

const byId = new Map(FLOW_NODES.map((n) => [n.id, n]));

export const nodeOf = (id: string): GraphNode | undefined => byId.get(id);

/** 出边：这个节点往下能去哪儿。user_talk 有几个出边就摆几张待选卡片 */
export const nextNodes = (id: string): GraphNode[] =>
  FLOW_EDGES.filter((e) => e.from === id)
    .map((e) => byId.get(e.to))
    .filter((n): n is GraphNode => !!n);

const parentOf = (id: string): string | undefined =>
  FLOW_EDGES.find((e) => e.to === id)?.from;

/**
 * 末端节点：没有出边的节点。
 *
 * 设计上**不给末端节点画一条「回开始」的边** —— 每个末端都往开始连一根线，
 * 图会乱成一团。真相是「走到末端就自动回到开始节点」：这是引擎的行为，
 * 不是图上的边。所以这里只给一个判定，reducer 拿它决定 advance 的落点。
 */
export const isTerminal = (id: string): boolean => nextNodes(id).length === 0;

/**
 * 当前节点所在的那条分支：从最近的 user_talk 后面那个节点起，
 * 一直走到下一个 user_talk（含），或者走到头。自己就是 user_talk 时返回空。
 */
export const branchChain = (id: string): GraphNode[] => {
  if (!byId.has(id)) return [];
  // 往上找最近的 user_talk，它后面那个就是分支头
  let head = id;
  let p = parentOf(head);
  while (p && byId.get(p)?.type !== 'user_talk') {
    head = p;
    p = parentOf(head);
  }
  if (byId.get(head)?.type === 'user_talk') return [];
  const out: GraphNode[] = [];
  let cur = byId.get(head);
  while (cur) {
    out.push(cur);
    if (cur.type === 'user_talk') break;
    const nx = nextNodes(cur.id);
    if (nx.length !== 1) break; // 走到头，或者又分岔：到这儿为止
    cur = nx[0];
  }
  return out;
};

/** 节点 → 流程行上的卡片（同一个节点，两种叫法） */
export const asChoice = (n: GraphNode): FlowChoice => ({
  id: n.id,
  label: n.title,
  type: n.type,
});
