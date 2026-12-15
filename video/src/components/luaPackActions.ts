// lua 包装：命令行太复杂写不了规则 → 包装成简单参数 → 多条命令合成一个 → 模式里直接放行。
//
// 只认「讲到第几步」一个状态，进度全靠 time 和这一步的起始帧算。

export type LuaPackState = {
  step: number;
  since: number;
};

export const STEP = {
  rule: 0,
  pack: 1,
  combine: 2,
  pass: 3,
  outro: 4,
} as const;

export type PackAction = {type: 'go'; step: number};

export const EMPTY_PACK: LuaPackState = {step: 0, since: 0};

export const reduce = (s: LuaPackState, a: PackAction, at = 0): LuaPackState => ({
  step: a.step,
  since: at,
});

/** 要包的那条命令。太长，一句话装不下，折成三行 */
export const CMD_LINES = [
  'cargo check --message-format=short 2>&1',
  '  | grep -E "error|warning"',
  '  | head -10',
];

/** 想拿规则拦住它：正则越写越长，最后写不出来 */
export const RULE_HEAD = '  if cmd:match("';
export const RULE_TAIL = '") then';
export const RULE_PATTERN = [
  'cargo check',
  '.*grep',
  '.*head',
  '.*-E',
  '.*2>&1',
  '.*--message',
  '.*short',
  '.*-10',
  '.*error',
  '.*warning',
];
/** 到第几段正则就溢出：再往后写，一行装不下 */
export const RULE_OVERFLOW = 6;

/** 包装后的脚本 */
export const PACK_SCRIPT = [
  '-- cargo_check.lua',
  'local function run(p)',
  '  return sh("cargo check --message-format=short 2>&1"',
  '    .. " | grep -E \'error|warning\'"',
  '    .. " | head -" .. p.limit)',
  'end',
  '',
  'return {',
  '  name = "cargo_check",',
  '  chineseName = "检查 Rust 编译",',
  '  params = { limit = 10 },',
  '  run = run,',
  '}',
];

/** 包装好的工具卡 */
export const PACK_TOOL = {
  api: 'lua_cargo_check',
  zh: '检查 Rust 编译',
  params: [{key: 'limit', value: '10'}],
};

/** 几个总是一起跑的命令 */
export const BROWSER_STEPS = [
  {api: 'browser_open', zh: '打开页面'},
  {api: 'browser_shot', zh: '截图'},
  {api: 'browser_click', zh: '点「下一页」'},
  {api: 'browser_text', zh: '取正文'},
];

export const BROWSER_TOOL = {
  api: 'lua_browser_flow',
  zh: '采集页面内容',
  params: [{key: 'url', value: 'example.com/list'}],
};

/** 模式里直接放行 */
export const PASS_TOOL = {
  api: 'lua_cargo_check',
  zh: '检查 Rust 编译',
  params: [{key: 'limit', value: '10'}],
  reply: '0 errors · 2 warnings',
};

export const OUTRO_LINES = ['写在 lua 里', '认的是参数，不是命令行'];
