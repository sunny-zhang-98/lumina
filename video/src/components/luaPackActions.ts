// lua 包装：浏览器自动化步骤太乱拦不住 → 包装成简单参数 → 多步合成一个 → 模式里直接放行。
//
// 场景：量化平台改不了代码，只能上浏览器；但让 AI 每次现生成步骤，容易点错。
//
// 只认「讲到第几步」一个状态，进度全靠 time 和这一步的起始帧算。

export type LuaPackState = {
  step: number;
  since: number;
};

export const STEP = {
  rule: 0,
  pack: 1,
  pass: 2,
  outro: 3,
} as const;

export type PackAction = {type: 'go'; step: number};

export const EMPTY_PACK: LuaPackState = {step: 0, since: 0};

export const reduce = (s: LuaPackState, a: PackAction, at = 0): LuaPackState => ({
  step: a.step,
  since: at,
});

/** AI 直接跑浏览器要敲的几条命令。五步，一条一条来 */
export const CMD_LINES = [
  'browser open https://quant.x.com/rank',
  'browser click "#sector" && browser type "白酒"',
  'browser click "#query" && browser text ".rank-table"',
];

/** 想拿规则拦住它：正则越写越长，最后写不出来 */
export const RULE_HEAD = '  if cmd:match("';
export const RULE_TAIL = '") then';
export const RULE_PATTERN = [
  'browser open',
  '.*quant\\.x\\.com',
  '.*/rank',
  '.*click',
  '.*#sector',
  '.*type',
  '.*白酒',
  '.*#query',
  '.*text',
  '.*rank-table',
];
/** 到第几段正则就溢出：再往后写，一行装不下 */
export const RULE_OVERFLOW = 6;

/** 包装后的脚本：五步写死，只把查询条件暴露成参数 */
export const PACK_SCRIPT = [
  '-- quant_rank.lua',
  'local function run(p)',
  '  browser.open("https://quant.x.com/rank")',
  '  browser.click("#sector")',
  '  browser.type("#keyword", p.keyword)',
  '  browser.click("#query")',
  '  return browser.text(".rank-table", p.limit)',
  'end',
  '',
  'return {',
  '  name = "quant_rank",',
  '  chineseName = "查板块排行",',
  '  params = { keyword = "", limit = 20 },',
  '  run = run,',
  '}',
];

/** 包装好的工具卡 */
export const PACK_TOOL = {
  api: 'lua_quant_rank',
  zh: '查板块排行',
  params: [
    {key: 'keyword', value: '白酒'},
    {key: 'limit', value: '20'},
  ],
};

/** 模式里直接放行 */
export const PASS_TOOL = {
  api: 'lua_quant_rank',
  zh: '查板块排行',
  params: [
    {key: 'keyword', value: '白酒'},
    {key: 'limit', value: '20'},
  ],
  reply: '20 rows · 贵州茅台 1680.5 · 泸州老窖 213.2',
};

/** 每幕一句字幕，固定贴在画面下方 */
export const CAPTIONS: Record<number, string> = {
  [STEP.rule]: 'AI 每次现写，动作都不重样，规则根本拦不住；\n    全靠人审，又太费时间',
  [STEP.pack]: '五步浏览器操作藏进同一个脚本，注册成工具，只露 keyword 和 limit',
  [STEP.pass]: '浏览器的动作被包成安全调用，接进流程直接放行',
};

export const OUTRO_LINES = ['浏览器流程写在 lua 里', '不改他们一行代码'];
