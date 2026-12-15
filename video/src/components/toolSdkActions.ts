// 给业务前端接 AI —— 状态与数据。
//
// 这一段只认「讲到第几步」一个状态：点亮到第几项、填到第几个字段、连线走到哪，
// 全部由 time 和这一步的起始帧算出来，不进状态。

export type ToolSdkState = {
  step: number;
  since: number;
};

export const STEP = {
  npm: 0,
  define: 1,
  world: 2,
  connect: 3,
  tabs: 4,
  mode: 5,
  mcp: 6,
  run: 7,
  peek: 8,
  cases: 9,
  outro: 10,
} as const;

export type SdkAction = {type: 'go'; step: number};

export const EMPTY_SDK: ToolSdkState = {step: 0, since: 0};

export const reduce = (s: ToolSdkState, a: SdkAction, at = 0): ToolSdkState => ({
  step: a.step,
  since: at,
});

/** 注册到 Lumina 的三个工具 */
export const TOOLS = [
  {name: 'oa.leave.create', zh: '提交请假申请'},
  {name: 'oa.form.read', zh: '读当前表单'},
  {name: 'oa.form.suggest', zh: '给修改建议'},
];

/** 业务页面上这张请假单 —— 字段就是工具的参数 */
export const FIELDS = [
  {key: 'type', label: '请假类型', value: '年假'},
  {key: 'start', label: '开始时间', value: '2024-06-03'},
  {key: 'days', label: '请假时长', value: '3 天'},
  {key: 'reason', label: '请假理由', value: '回老家办事'},
];

/** 你正在填的那一项 —— 它是页面上的值，不是 AI 传的参数 */
export const USER_TYPING = 3;

/** AI 看完当前表单给的三条建议 */
export const SUGGESTIONS = [
  {title: '理由太笼统', body: '补上交接人：已交接给李明'},
  {title: '天数和起始日对不上', body: '6/3 起 3 天含周末，实际 5 天'},
  {title: '类型可以改年假', body: '你还有 5 天年假，够用'},
];

/** 快切的五个场景 —— 每个都是页面上真的发生的一件事 */
export type Case = {
  kicker: string;
  say: string;
  /** 迷你页面的种类 */
  kind: 'table' | 'detail' | 'form' | 'outline' | 'hooks';
  /** 迷你窗口的标题 */
  win: string;
  /** 这条场景里调的工具 */
  tool: string;
  /** 工具卡上的回执 */
  reply: string;
  /** table：筛选条件 */
  cond?: string[];
  /** table：表格行 */
  rows?: string[];
  /** table：命中的行下标 */
  hits?: number[];
  /** detail：左边的文件列表 */
  files?: string[];
  /** detail：打开的是第几个 */
  open?: number;
  /** detail 的内容 / form 的「标签|值」/ outline 的条目 / hooks 的候选 */
  lines: string[];
};

export const CASES: Case[] = [
  {
    kicker: '数据筛选',
    say: '帮我筛出上个月金额大于 1000 的异常订单',
    kind: 'table',
    win: '订单列表 · 128 条',
    tool: 'oa.order.filter',
    reply: '筛出 2 条异常订单 · 已写进列表',
    cond: ['2024-05', '金额 > 1000', '状态 = 异常'],
    rows: [
      'ORD-2031 · 恒信物流 · ¥680 · 正常',
      'ORD-2034 · 华东电子 · ¥2,140 · 正常',
      'ORD-2041 · 华东电子 · ¥1,280 · 异常',
      'ORD-2044 · 远航科技 · ¥320 · 正常',
      'ORD-2047 · 恒信物流 · ¥3,400 · 异常',
      'ORD-2052 · 三润商贸 · ¥860 · 正常',
    ],
    hits: [2, 4],
    lines: [],
  },
  {
    kicker: '打开某个内容',
    say: '打开 3 号供应商的合同附件',
    kind: 'detail',
    win: '供应商 · 华东电子',
    tool: 'oa.file.open',
    reply: '已打开 合同 A-2024-031.pdf · 第 2 页',
    files: ['合同 A-2024-031.pdf', '报价单 B.docx', '对账 C.xlsx'],
    open: 0,
    lines: ['第 2 页 · 付款条款', '月结 30 天，逾期按 0.05% / 日计息', '预付 30%，验收后付清尾款'],
  },
  {
    kicker: '填文案',
    say: '给这个产品写一段卖点文案',
    kind: 'form',
    win: '发布内容',
    tool: 'oa.content.fill',
    reply: '已写入标题与正文',
    lines: ['标题|一台不打烊的实验室', '正文|三分钟搭好环境，剩下的时间都归你'],
  },
  {
    kicker: '填大纲',
    say: '把这个主题拆成五段大纲',
    kind: 'outline',
    win: '内容大纲',
    tool: 'oa.outline.write',
    reply: '已生成 5 段大纲',
    lines: ['为什么是现在', '三条旧路都不行', '换一个角度看', '落地要几步', '接下来会怎样'],
  },
  {
    kicker: '填钩子',
    say: '给这篇内容起三个开头钩子',
    kind: 'hooks',
    win: '开头钩子',
    tool: 'oa.hooks.write',
    reply: '已给出 3 个开头钩子',
    lines: ['你还在用文件夹管项目？', '我把三个月的工作交给了它', '这件事我一开始也不信'],
  },
];
