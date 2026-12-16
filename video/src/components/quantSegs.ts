// 量化选股（ToolSdkDemo 后半段）的段表。
//
// 前半段（npm / define / world / connect / tabs / mode）的段表仍然在
// toolSdkSegs.ts 里，没动。
//
// 这里只放「开始干活之后」的三节：lookup / compose / build。
// 每节一张独立表（时间都从 0 起），章里 pause(XXX_FRAMES) 直接引用导出的 total。

import {accumulate} from '../timeline/seg';

// ── ① lookup：查因子候选库 ────────────────────────────────────────────
//
// Lumina 里出一个工具卡（待审核）→ 业务窗口里弹出因子库 → 逐个勾 4 个 →
// 剩下两个灰掉 → 卡回执「已选 4 个因子」。

export const LOOKUP_SEGS = [
  {name: 'ask', frames: 24}, // 用户气泡
  {name: 'card', frames: 46}, // 工具卡
  {name: 'open', frames: 40}, // 业务窗口弹出因子库
  {name: 'tick', frames: 88}, // 六个因子：4 个勾上，2 个划过（每 14 帧一个）
  {name: 'receipt', frames: 62}, // 卡回执 + 助手回复
];
export const LOOKUP = accumulate(LOOKUP_SEGS);
export const LOOKUP_FRAMES = LOOKUP.total;

// ── ② compose：因子冲突检查 ──────────────────────────────────────────

export const COMPOSE_SEGS = [
  {name: 'ask', frames: 24},
  {name: 'card', frames: 46},
  {name: 'panel', frames: 34}, // 冲突面板滑出
  {name: 'c1', frames: 66}, // 第 1 条冲突：列出 → 裁定
  {name: 'c2', frames: 66},
  {name: 'c3', frames: 66},
  {name: 'receipt', frames: 58},
];
export const COMPOSE = accumulate(COMPOSE_SEGS);
export const COMPOSE_FRAMES = COMPOSE.total;

/** 一条冲突内部：先亮结论，再落裁定 */
export const CONFLICT_INNER_SEGS = [
  {name: 'show', frames: 26},
  {name: 'verdict', frames: 22},
  {name: 'rest', frames: 18},
];
export const CONFLICT_INNER = accumulate(CONFLICT_INNER_SEGS);

// ── ③ build：策略卡 + 淘汰漏斗 + 回测 ────────────────────────────────

export const BUILD_SEGS = [
  {name: 'ask', frames: 24},
  {name: 'card', frames: 46},
  {name: 'rules', frames: 96}, // 四条规则逐条亮（每 24）
  {name: 'funnel', frames: 90}, // 漏斗五格逐级（每 18）
  {name: 'backtest', frames: 96}, // 回测三条指标 + 净值曲线
  {name: 'receipt', frames: 70},
];
export const BUILD = accumulate(BUILD_SEGS);
export const BUILD_FRAMES = BUILD.total;

/** 回测内部：指标 → 曲线 */
export const BACKTEST_INNER_SEGS = [
  {name: 'm1', frames: 16},
  {name: 'm2', frames: 16},
  {name: 'm3', frames: 16},
  {name: 'curve', frames: 48},
];
export const BACKTEST_INNER = accumulate(BACKTEST_INNER_SEGS);
