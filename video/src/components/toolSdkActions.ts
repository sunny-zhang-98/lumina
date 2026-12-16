// 给业务前端接 AI —— 状态与数据。
//
// 这一段只认「讲到第几步」一个状态：点亮到第几项、填到第几个字段、连线走到哪，
// 全部由 time 和这一步的起始帧算出来，不进状态。
//
// ⚠️ 从「开始干活」起换成了量化选股场景：
//   工具 / 因子 / 冲突 / 规则 / 回测 的数据都在 quantActions.ts。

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

export {
  BACKTEST,
  CASES,
  CONFLICTS,
  FACTORS,
  FACTOR_SKIPPED,
  FUNNEL,
  QUANT_BRAND,
  RULES,
  TOOLS,
} from './quantActions';

export type {Case, Conflict, Factor, Rule} from './quantActions';
