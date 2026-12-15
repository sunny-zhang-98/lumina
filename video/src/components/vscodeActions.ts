// VS Code 编辑插件 —— 组件状态。
//
// 对应 DESIGN.md：
//   「我们提供了一个 vs code 编辑插件，除了提供常规的编辑」
//   「我们还提供了一个 open 工具，让 ai 帮你打开文件」
//
// 两件事落在这里：
//   ① open  —— AI 让你去「看」：切文件、展开目录、定位到某一行
//   ② edit  —— AI 让你「确认」：把改动以 diff 形式摊在编辑器里，你接受或拒绝
//
// 同 contextActions / flowActions / policyState：展示只认 state，state 只有一条路能变。

/** 一处改动：从第 start 行（1-based）起，删掉 remove，换成 add */
export type Hunk = {
  start: number;
  remove: string[];
  add: string[];
};

export type Diff = {
  file: string;
  hunks: Hunk[];
  /** 出 diff 的帧，组件拿它做淡入 */
  at: number;
  /** 处理结果；空 = 还挂着等你点 */
  resolved?: 'accept' | 'reject';
};

/** 编辑器右下角那张浮卡：AI 这次调的是什么 */
export type AICall = {
  tool: 'open_file' | 'write_file';
  /** 参数，一行展示 */
  args: string;
  at: number;
};

export type VSCodeState = {
  /** 当前打开的文件，对应 FILES 的 key */
  current: string;
  /** 当前高亮的行（1-based），0 = 不高亮 */
  line: number;
  /** 展开了哪些目录，存节点 key */
  dirs: string[];
  diff?: Diff;
  call?: AICall;
};

export const EMPTY_VSCODE: VSCodeState = {
  current: 'VSCodePanel.tsx',
  line: 0,
  dirs: ['video', 'video/src', 'video/src/components'],
};

export type VSCodeAction =
  /** 打开文件并定位；reveal 列出要展开的目录（文件树自己展开） */
  | {type: 'open'; file: string; line: number; reveal?: string[]}
  /** AI 写入改动，编辑器里出 diff */
  | {type: 'edit'; file: string; hunks: Hunk[]}
  /** 接受 / 拒绝，收到 resolved 里 */
  | {type: 'accept'}
  | {type: 'reject'};

export const reduce = (
  s: VSCodeState,
  a: VSCodeAction,
  at = 0,
): VSCodeState => {
  switch (a.type) {
    case 'open':
      return {
        ...s,
        current: a.file,
        line: a.line,
        dirs: [...new Set([...s.dirs, ...(a.reveal ?? [])])],
        // 换文件就把上一个 diff 收掉，避免叠在别的文件上
        diff: undefined,
        call: {
          tool: 'open_file',
          args: `${a.file}:${a.line}`,
          at,
        },
      };

    case 'edit':
      return {
        ...s,
        current: a.file,
        line: 0,
        diff: {file: a.file, hunks: a.hunks, at},
        call: {
          tool: 'write_file',
          args: `${a.file} · ${a.hunks.reduce((n, h) => n + h.add.length, 0)} 行`,
          at,
        },
      };

    case 'accept':
    case 'reject':
      return s.diff ? {...s, diff: {...s.diff, resolved: a.type}} : s;
  }
};
