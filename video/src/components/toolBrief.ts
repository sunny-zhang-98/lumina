// 工具「简写」模板。
//
// 照抄 src/agent/context.rs 的 summarize_turn / render_tool_call：
//   一次工具调用压成一行 `api 名: params_text 渲染结果`
//   模板由工具自己定义（{{ var }} + {% if var %}），和前端 toolTemplate.ts 同源
//   没有模板或渲染失败，就只留 api 名
//
// 一轮的简写产物是多行文本，不是一句话：
//   用户：<意图>
//   调用：
//   fs_read_file: 读取 src/App.vue
//   fs_run_command: $ cargo check
//   助手：<首尾各 200 字>

import type {ContextTurn} from './ContextCompare';

// ---------------------------------------------------------------- 模板表

/** 工具 api 名 → params_text。只收本条视频用得上的那些 */
export const TOOL_PARAMS_TEXT: Record<string, string> = {
  fs_read_file: '读取 {{ path }}',
  fs_read_file_focus: '聚焦 {{ path }} 第 {{ line }} 行',
  fs_read_file_glance: '扫视 {{ path }} 第 {{ line }} 行附近 {{ window }} 行',
  fs_glob: '查找 {{ pattern }}',
  fs_grep: '在 {{ directory }} 里搜 {{ pattern }}{% if include %}（{{ include }}）{% endif %}',
  fs_list_dir: '列出 {{ path }}',
  fs_write_file: '写入 {{ path }}',
  fs_apply_edit: '编辑 {{ path }}',
  fs_move_lines:
    '{{ from }} 第 {{ start_line }}-{{ end_line }} 行 → {{ to }} 第 {{ insert_after }} 行后',
  fs_run_command: '$ {{ command }}',
  vscode_open_file: '打开 {{ path }}',
  lua_cargo_check: '检查 Rust 编译',
  lua_frontend_check: '检查前端类型',
};

/** 参数描述最多留这么长：简写是为了省字，不是换个行抄一遍 */
const PARAMS_MAX = 80;

// ---------------------------------------------------------------- 渲染

const valueOf = (v: unknown): string => {
  if (v === undefined || v === null) return '';
  if (Array.isArray(v)) return v.join(' ');
  return String(v);
};

/**
 * 迷你 tera：只认 `{{ var }}` 和 `{% if var %}…{% endif %}`。
 * 真实现走 tera，这里不引依赖，够用就行。
 */
export const renderTemplate = (tpl: string, input: Record<string, unknown>): string => {
  const out = tpl.replace(
    /\{%\s*if\s+(\w+)\s*%\}([\s\S]*?)\{%\s*endif\s*%\}/g,
    (_m, key: string, body: string) => (valueOf(input[key]) ? body : ''),
  );
  return out
    .replace(/\{\{\s*(\w+)\s*\}\}/g, (_m, key: string) => valueOf(input[key]))
    .trim();
};

/** 一次工具调用的参数描述（不含 api 名） */
export const paramsText = (api: string, input?: Record<string, unknown>): string => {
  const tpl = TOOL_PARAMS_TEXT[api];
  if (!tpl || !input) return '';
  const s = renderTemplate(tpl, input);
  if (!s) return '';
  return s.length > PARAMS_MAX ? `${s.slice(0, PARAMS_MAX)}…` : s;
};

/** 一次工具调用压成一行：`fs_read_file: 读取 src/main.rs` */
export const renderToolCall = (api: string, input?: Record<string, unknown>): string => {
  if (!api) return '';
  const p = paramsText(api, input);
  return p ? `${api}: ${p}` : api;
};

// ---------------------------------------------------------------- 助手连续干活：模拟调用序列

const WORK_FILES = [
  'src/theme.css',
  'src/App.tsx',
  'src/main.rs',
  'frontend/src/views/Setting.vue',
];
const WORK_KEYS = ['--bg', '#1a1d24', 'prefers-color-scheme', 'useTheme'];

/** 一轮里助手连续干活的调用序列。确定性：同一个 i 永远是同一次调用 */
const WORK_APIS: {api: string; input: (i: number) => Record<string, unknown>}[] = [
  {api: 'fs_read_file', input: (i) => ({path: WORK_FILES[i % WORK_FILES.length]})},
  {api: 'fs_grep', input: (i) => ({directory: 'src', pattern: WORK_KEYS[i % WORK_KEYS.length]})},
  {api: 'vscode_open_file', input: (i) => ({path: WORK_FILES[(i + 2) % WORK_FILES.length]})},
  {api: 'fs_apply_edit', input: (i) => ({path: WORK_FILES[(i + 1) % WORK_FILES.length]})},
  {api: 'fs_run_command', input: (i) => ({command: i % 3 === 0 ? 'pnpm build' : 'cargo check'})},
  {api: 'lua_cargo_check', input: () => ({})},
];

export const workCall = (i: number): {api: string; input: Record<string, unknown>} => {
  const w = WORK_APIS[i % WORK_APIS.length];
  return {api: w.api, input: w.input(i)};
};

/** 干活的第 i 次调用压成一行 */
export const workCallLine = (i: number): string => {
  const c = workCall(i);
  return renderToolCall(c.api, c.input);
};

// ---------------------------------------------------------------- 一轮的简写

/** 助手文本首尾各留这么多字，中间省略（照抄 ASSISTANT_EDGE） */
const ASSISTANT_EDGE = 200;

const headTail = (text: string): string => {
  const chars = [...text];
  if (chars.length <= ASSISTANT_EDGE * 2) return text;
  return `${chars.slice(0, ASSISTANT_EDGE).join('')}…${chars.slice(-ASSISTANT_EDGE).join('')}`;
};

/**
 * 一整轮压成多行文本。口径同 summarize_turn：
 * 用户意图原样留，工具调用一行一个（各按自己的模板），助手回复取首尾。
 */
export const briefTurnLines = (t: ContextTurn): string[] => {
  const lines: string[] = [`用户：${t.user}`];

  const tools: string[] = [];
  for (const m of t.replies) {
    if (m.block.kind !== 'tool') continue;
    const line = renderToolCall(m.block.api ?? '', m.block.input);
    if (line) tools.push(line);
  }
  // 连续干活那段是真的几百次调用，简写就一行一个列全
  if (t.bulk) {
    for (let i = 0; i < t.bulk.count; i++) tools.push(workCallLine(i));
  }
  if (tools.length) lines.push('调用：', ...tools);

  const reply = t.replies
    .filter((m) => m.block.kind === 'text')
    .map((m) => m.block.lines.join(''))
    .find((s) => s.length > 0);
  if (reply) lines.push(`助手：${headTail(reply)}`);

  return lines;
};
