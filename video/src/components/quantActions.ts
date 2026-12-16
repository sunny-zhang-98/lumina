// 量化选股 · 状态与数据。
//
// 场景：投顾在「选股策略工作台」里造一套**选股规则**。
//   ① 查 —— 因子候选库（勾选因子）
//   ② 选 —— 因子冲突清单（逐条裁定）
//   ③ 造 —— 规则卡 + 淘汰漏斗 + 回测净值
//
// 只认「讲到第几步」一个状态：勾到第几个、裁到第几条、漏斗滚到第几个数字，
// 全部由 time 和这一步的起始帧算出来，不进状态。

export const STEP = {
  npm: 0,
  define: 1,
  world: 2,
  connect: 3,
  tabs: 4,
  mode: 5,
  /** ① 查：因子候选库 */
  lookup: 6,
  /** ② 选：冲突清单 */
  compose: 7,
  /** ③ 造：策略卡 + 回测 */
  build: 8,
  cases: 9,
  outro: 10,
} as const;

/** 注册到 Lumina 的三个工具（原 OA 三件套换成量化三件套） */
export const TOOLS = [
  {name: 'quant.factor.lookup', zh: '查因子候选库'},
  {name: 'quant.rule.compose', zh: '因子冲突检查'},
  {name: 'quant.strategy.build', zh: '生成策略与回测'},
];

/** ① 因子候选库 —— 大白话规则，不写公式 */
export type Factor = {
  /** 工具里用的名字 */
  id: string;
  /** 大白话规则（观众看这句就懂） */
  rule: string;
  /** 命中股票数 */
  hits: string;
  /** 近 5 年表现一句话 */
  note: string;
};

export const FACTORS: Factor[] = [
  {id: 'roe', rule: '连续 3 年净资产收益率 > 15%', hits: '1,800 只', note: '长期跑赢'},
  {id: 'debt', rule: '资产负债率 < 40%', hits: '1,240 只', note: '回撤更小'},
  {id: 'pe', rule: '市盈率低于同行中位数', hits: '1,100 只', note: '便宜'},
  {id: 'grow', rule: '近 1 年营收增速 > 20%', hits: '1,300 只', note: '在长'},
  {id: 'roic', rule: '投入资本回报率 > 12%', hits: '980 只', note: '赚钱'},
  {id: 'cash', rule: '经营现金流为正', hits: '2,600 只', note: '不靠账面'},
];

/** 总监勾掉的两个（演示用：并不是全选，人要做取舍） */
export const FACTOR_SKIPPED = [4, 5];

/** ② 冲突清单 —— AI 把选中的因子叠起来，主动挑毛病 */
export type Conflict = {
  /** 哪两条因子打架 */
  pair: string;
  /** 后果说人话 */
  result: string;
  /** 建议 */
  advice: string;
  /** 冲突严重度：red = 硬伤，warm = 权衡 */
  level: 'red' | 'warm';
  /** 演示里总监怎么裁的：adopt = 采纳建议，hold = 保留，mark = 标记风险 */
  verdict: 'adopt' | 'hold' | 'mark';
};

export const CONFLICTS: Conflict[] = [
  {
    pair: '便宜 + 在长',
    result: '两个同时满足只剩 12 只，分散不了风险',
    advice: '把「便宜」放宽到同行 80 分位',
    level: 'red',
    verdict: 'adopt',
  },
  {
    pair: '不借钱 + 在长',
    result: '历史上有 6 个月同时满足的只跑输大盘',
    advice: '保留，但权重压到 20%',
    level: 'warm',
    verdict: 'hold',
  },
  {
    pair: '连续赚钱 + 不借钱',
    result: '几乎无冲突，但会漏掉高成长公司',
    advice: '标记为已知风险，回测里单独看',
    level: 'warm',
    verdict: 'mark',
  },
];

/** ③ 造的产物 —— 规则卡（带权重） */
export type Rule = {
  /** 第几条 */
  no: number;
  rule: string;
  /** 权重百分比 */
  weight: number;
  /** 一条规则挑完还剩多少只 */
  left: string;
};

export const RULES: Rule[] = [
  {no: 1, rule: '连续 3 年净资产收益率 > 15%', weight: 30, left: '1,900'},
  {no: 2, rule: '资产负债率 < 40%', weight: 20, left: '740'},
  {no: 3, rule: '市盈率低于同行中位数', weight: 25, left: '210'},
  {no: 4, rule: '近 1 年营收增速 > 20%', weight: 25, left: '47'},
];

/** 淘汰漏斗：每一步剩多少只（第一格是全市场） */
export const FUNNEL = ['5,200', '1,900', '740', '210', '47'];

/** 回测结论 */
export const BACKTEST = {
  annual: '18.7%',
  drawdown: '21%',
  winRate: '63%',
  benchmark: '基准沪深 300',
};

/** 快切的五个场景 —— 每个都是工作台上真的发生的一件事 */
export type Case = {
  kicker: string;
  say: string;
  /** 迷你页面的种类 */
  kind: 'table' | 'detail' | 'form' | 'outline' | 'hooks';
  /** 迷你窗口的标题 */
  win: string;
  /** 浏览器外壳上地址栏的 URL */
  url: string;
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

/** 快切五个场景 —— 量化研究每天都会做的事 */
export const CASES: Case[] = [
  {
    kicker: '筛股票',
    say: '把上周回撤超过 8% 的票筛出来',
    kind: 'table',
    win: '持仓池 · 128 只',
    url: 'https://quant.example.com/pool',
    tool: 'quant.pool.filter',
    reply: '筛出 2 只回撤超 8% · 已写进列表',
    cond: ['近 7 日', '回撤 > 8%', '持仓'],
    rows: [
      '600519 · 贵州茅台 · -2.1% · 正常',
      '000858 · 五 粮 液 · -1.4% · 正常',
      '300750 · 宁德时代 · -8.6% · 异常',
      '601012 · 隆基绿能 · -3.2% · 正常',
      '002594 · 比亚迪 · -9.4% · 异常',
      '600036 · 招商银行 · -0.8% · 正常',
    ],
    hits: [2, 4],
    lines: [],
  },
  {
    kicker: '打开某只票的数据',
    say: '打开宁德时代的财务摘要',
    kind: 'detail',
    win: '宁德时代 · 300750',
    url: 'https://quant.example.com/stock/300750',
    tool: 'quant.stock.open',
    reply: '已打开 财务摘要 · 2024Q1',
    files: ['财务摘要 2024Q1.pdf', '研报 东部证券.pdf', '股东结构.xlsx'],
    open: 0,
    lines: ['2024Q1 · 财务摘要', '营收 798 亿（同比 -10%），净利 105 亿（同比 -25%）', '毛利率 26.4%，同比下降 2.1 个百分点'],
  },
  {
    kicker: '写基金方案',
    say: '给这只产品写一段招募说明',
    kind: 'form',
    win: '产品招募说明',
    url: 'https://quant.example.com/fund/new',
    tool: 'quant.fund.write',
    reply: '已写入标题与正文',
    lines: ['标题|稳健成长期权策略一号', '正文|从全市场筛出 47 只，年化 18.7%，最大回撤 21%'],
  },
  {
    kicker: '拆调仓计划',
    say: '把下期调仓拆成五步',
    kind: 'outline',
    win: '调仓计划',
    url: 'https://quant.example.com/rebalance',
    tool: 'quant.rebalance.plan',
    reply: '已生成 5 步计划',
    lines: ['先减老仓位', '再进新候选', '按权重补足', '复核行业暴露', '盯一天再看'],
  },
  {
    kicker: '起个产品名',
    say: '给这个策略起三个产品名',
    kind: 'hooks',
    win: '产品名候选',
    url: 'https://quant.example.com/fund/name',
    tool: 'quant.fund.name',
    reply: '已给出 3 个产品名',
    lines: ['倍安心成长一号', '四因子稳健增强', '长期精选 · 不动如山'],
  },
];

/** 品牌色 */
export const QUANT_BRAND = {
  tabTitle: '策略工作台',
  tabApp: '量化研究平台',
  url: 'https://quant.example.com/factor',
};
