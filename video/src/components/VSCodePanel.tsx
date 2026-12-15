// VS Code 编辑插件 —— 窗口本体。
//
// 对应 DESIGN.md：
//   「我们提供了一个 vs code 编辑插件，除了提供常规的编辑」
//   「我们还提供了一个 open 工具，让 ai 帮你打开文件」
//
// 画面上就一个真实的编辑器窗口：文件树、标签页、代码、状态栏；
// 右侧浮一张卡，说明 AI 这次调的是哪个工具、带什么参数。
// 组件只认 (state, time)，窗口不持有任何自己的状态。
//
// 颜色全部取自 theme.ts。
// 浅色主题下编辑器也走浅色（background = surface2），窗口那三个圆点仍在。

import React from 'react';
import {interpolate} from 'remotion';
import {COLOR, EASE, FONT} from '../theme';
import {tokenize} from './codeColor';
import type {Lang} from './codeColor';
import type {Diff, VSCodeState} from './vscodeActions';

const WIN_W = 1420;
const WIN_H = 780;
const SIDE_W = 240;
const LINE_H = 26;

const clamp01 = (v: number) => Math.min(1, Math.max(0, v));
const ease = (v: number) =>
  interpolate(clamp01(v), [0, 1], [0, 1], {easing: EASE.out});

const rgba = (hex: string, a: number) => {
  const n = parseInt(hex.slice(1), 16);
  return `rgba(${(n >> 16) & 255}, ${(n >> 8) & 255}, ${n & 255}, ${a})`;
};

// ---------------------------------------------------------------- 文件内容

/** 演示里打开的那几个文件，行号要和 hunks 的 start 对上 */
export const FILES: Record<string, {lang: Lang; lines: string[]}> = {
  'VSCodePanel.tsx': {
    lang: 'ts',
    lines: [
      '// VS Code 编辑插件 —— 窗口本体。',
      "import React from 'react';",
      "import {COLOR, FONT} from '../theme';",
      "import {buildRows} from './vscodeRows';",
      '',
      'export const VSCodePanel: React.FC<{',
      '  state: VSCodeState;',
      '  time: number;',
      '}> = ({state, time}) => {',
      '  const file = FILES[state.current];',
      '',
      '  return (',
      '    <div style={{width: 1420}}>',
      '      <TitleBar />',
      '      <Tabs />',
      '      <Editor rows={buildRows(file.lines)} />',
      '    </div>',
      '  );',
      '};',
    ],
  },
  'codeColor.tsx': {
    lang: 'ts',
    lines: [
      '// 极简语法着色：一行代码 → 一串着色片段。',
      "import React from 'react';",
      "import {COLOR} from '../theme';",
      '',
      "export type Lang = 'lua' | 'ts';",
      '',
      'const KEYWORDS: Record<Lang, Set<string>> = {',
      "  lua: new Set(['function', 'then', 'return']),",
      "  ts: new Set(['const', 'let', 'export']),",
      '};',
      '',
      'export const tokenize = (line: string, lang: Lang = "lua") => {',
      '  const re = RE[lang];',
      '  re.lastIndex = 0;',
      '  return scan(line, re, KEYWORDS[lang]);',
      '};',
    ],
  },
  'vscodeActions.ts': {
    lang: 'ts',
    lines: [
      '// VS Code 编辑插件 —— 组件状态。',
      '',
      'export type AICall = {',
      "  tool: 'open_file' | 'write_file';",
      '  args: string;',
      '  at: number;',
      '};',
      '',
      'export type VSCodeState = {',
      '  current: string;',
      '  line: number;',
      '  dirs: string[];',
      '  diff?: Diff;',
      '};',
    ],
  },
  'policyState.ts': {
    lang: 'ts',
    lines: [
      '// 工具策略 —— 统一状态。',
      '',
      'export type PolicyView = ',
      "  | 'board'",
      "  | 'editor'",
      "  | 'pipeline';",
      '',
      'export const reduce = (s, a, at = 0) => {',
      '  switch (a.type) {',
      '    // ...',
      '  }',
      '};',
    ],
  },
};

// ---------------------------------------------------------------- 文件树

type TreeItem = {
  key: string;
  name: string;
  kind: 'dir' | 'file';
  children?: TreeItem[];
};

const TREE: TreeItem[] = [
  {
    key: 'video',
    name: 'video',
    kind: 'dir',
    children: [
      {
        key: 'video/src',
        name: 'src',
        kind: 'dir',
        children: [
          {
            key: 'video/src/components',
            name: 'components',
            kind: 'dir',
            children: [
              {key: 'VSCodePanel.tsx', name: 'VSCodePanel.tsx', kind: 'file'},
              {key: 'vscodeActions.ts', name: 'vscodeActions.ts', kind: 'file'},
              {key: 'codeColor.tsx', name: 'codeColor.tsx', kind: 'file'},
              {key: 'policyState.ts', name: 'policyState.ts', kind: 'file'},
            ],
          },
          {
            key: 'video/src/scenes',
            name: 'scenes',
            kind: 'dir',
            children: [
              {key: 'scenes', name: 'index.ts', kind: 'file'},
              {key: 'timeline', name: 'timeline.ts', kind: 'file'},
            ],
          },
          {key: 'theme.ts', name: 'theme.ts', kind: 'file'},
        ],
      },
    ],
  },
  {
    key: 'src',
    name: 'src',
    kind: 'dir',
    children: [
      {key: 'agent', name: 'agent', kind: 'dir'},
      {key: 'components', name: 'components', kind: 'dir'},
    ],
  },
];

// ---------------------------------------------------------------- 行模型

type Tone = 'plain' | 'del' | 'add' | 'new';

type Row = {
  key: string;
  /** 行号；新增行显示 + */
  no: string;
  text: string;
  tone: Tone;
  /** 原文件行号，用来对高亮行 */
  src?: number;
};

/**
 * 原文件 + diff → 要渲染的行。
 * 未处理：红色删除行和绿色新增行都摊出来，行号按原文件走。
 * 接受后：删除行撤掉，新增行留着（tone=new 做一次淡出）。
 * 拒绝：什么都不变。
 */
const buildRows = (lines: string[], diff?: Diff): Row[] => {
  const rows: Row[] = [];

  if (!diff || diff.resolved === 'reject') {
    lines.forEach((text, i) => {
      rows.push({key: `p${i}`, no: String(i + 1), text, tone: 'plain', src: i + 1});
    });
    return rows;
  }

  const accepted = diff.resolved === 'accept';
  const hunks = [...diff.hunks].sort((a, b) => a.start - b.start);
  let i = 0;
  let n = 1;

  const pushPlain = () => {
    rows.push({
      key: `p${i}`,
      no: String(n),
      text: lines[i],
      tone: 'plain',
      src: accepted ? undefined : i + 1,
    });
    i++;
    n++;
  };

  for (const h of hunks) {
    while (i < h.start - 1 && i < lines.length) pushPlain();

    if (accepted) {
      h.add.forEach((text, k) => {
        rows.push({key: `a${h.start}-${k}`, no: String(n), text, tone: 'new'});
        n++;
      });
    } else {
      h.remove.forEach((text, k) => {
        rows.push({
          key: `d${h.start}-${k}`,
          no: String(i + k + 1),
          text,
          tone: 'del',
          src: i + k + 1,
        });
      });
      h.add.forEach((text, k) => {
        rows.push({key: `a${h.start}-${k}`, no: '+', text, tone: 'add'});
      });
    }

    i += h.remove.length;
  }

  while (i < lines.length) pushPlain();

  return rows;
};

const TONE: Record<Tone, {bg: string; fg: string; no: string}> = {
  plain: {bg: 'transparent', fg: COLOR.text, no: COLOR.textFaint},
  del: {bg: rgba(COLOR.accentRed, 0.14), fg: rgba(COLOR.accentRed, 0.92), no: rgba(COLOR.accentRed, 0.7)},
  add: {bg: rgba(COLOR.accentGreen, 0.14), fg: rgba(COLOR.accentGreen, 0.95), no: rgba(COLOR.accentGreen, 0.7)},
  new: {bg: rgba(COLOR.accentGreen, 0.08), fg: COLOR.text, no: COLOR.textFaint},
};

// ---------------------------------------------------------------- 组件

export const VSCodePanel: React.FC<{
  state: VSCodeState;
  time: number;
}> = ({state, time}) => {
  const file = FILES[state.current] ?? FILES['VSCodePanel.tsx'];
  // diff 只属于它自己那个文件，切走了就不该跟着走
  const diff = state.diff && state.diff.file === state.current ? state.diff : undefined;
  const rows = buildRows(file.lines, diff);

  const diffIn = diff ? ease((time - diff.at) / 14) : 1;
  const call = state.call;
  const callIn = call ? ease((time - call.at) / 12) : 0;

  const tree = (items: TreeItem[], depth: number): React.ReactNode[] =>
    items.flatMap((it) => {
      const open = it.kind === 'dir' && state.dirs.includes(it.key);
      const on = it.kind === 'file' && state.current === it.key;
      const node = (
        <div
          key={it.key}
          style={{
            display: 'flex',
            alignItems: 'center',
            gap: 8,
            height: 26,
            paddingLeft: 12 + depth * 14,
            paddingRight: 10,
            borderRadius: 5,
            background: on ? rgba(COLOR.accent, 0.16) : 'transparent',
          }}
        >
          <span
            style={{
              width: 10,
              fontSize: 11,
              color: it.kind === 'dir' ? COLOR.textFaint : 'transparent',
            }}
          >
            {open ? '▾' : '▸'}
          </span>
          <span
            style={{
              fontFamily: FONT.mono,
              fontSize: 14,
              color: on ? COLOR.text : it.kind === 'dir' ? COLOR.textDim : COLOR.textFaint,
            }}
          >
            {it.name}
          </span>
        </div>
      );
      if (!open || !it.children) return [node];
      return [node, ...tree(it.children, depth + 1)];
    });

  return (
    <div style={{display: 'flex', gap: 24, alignItems: 'flex-start'}}>
      <div
        style={{
          width: WIN_W,
          height: WIN_H,
          display: 'flex',
          flexDirection: 'column',
          background: COLOR.bgSoft,
          border: `1.5px solid ${COLOR.border}`,
          borderRadius: 12,
          overflow: 'hidden',
        }}
      >
        {/* 标题栏 */}
        <div
          style={{
            height: 44,
            flexShrink: 0,
            display: 'flex',
            alignItems: 'center',
            gap: 8,
            padding: '0 18px',
            background: COLOR.surface2,
            borderBottom: `1px solid ${COLOR.border}`,
          }}
        >
          {['#FF5F57', '#FEBC2E', '#28C840'].map((c) => (
            <span
              key={c}
              style={{width: 11, height: 11, borderRadius: 999, background: c}}
            />
          ))}
          <span
            style={{
              marginLeft: 14,
              fontSize: 15,
              color: COLOR.textDim,
              fontFamily: FONT.mono,
            }}
          >
            lumina — VSCode 编辑插件
          </span>
        </div>

        {/* 标签页 */}
        <div
          style={{
            height: 40,
            flexShrink: 0,
            display: 'flex',
            alignItems: 'stretch',
            background: COLOR.surface2,
            borderBottom: `1px solid ${COLOR.border}`,
          }}
        >
          {state.current !== 'VSCodePanel.tsx' ? (
            <Tab name="VSCodePanel.tsx" on={false} />
          ) : null}
          <Tab name={state.current} on />
        </div>

        {/* 主体 */}
        <div style={{flex: 1, display: 'flex', minHeight: 0}}>
          <div
            style={{
              width: SIDE_W,
              flexShrink: 0,
              padding: '10px 8px',
              borderRight: `1px solid ${COLOR.border}`,
              background: COLOR.surface2,
              display: 'flex',
              flexDirection: 'column',
              gap: 1,
            }}
          >
            <div
              style={{
                fontSize: 11,
                letterSpacing: 1,
                color: COLOR.textFaint,
                padding: '2px 10px 8px',
              }}
            >
              资源管理器
            </div>
            {tree(TREE, 0)}
          </div>

          <div style={{flex: 1, minWidth: 0, overflow: 'hidden', background: COLOR.bgSoft}}>
            {rows.map((r) => {
              const t = TONE[r.tone];
              const hi = state.line > 0 && r.src === state.line;
              return (
                <div
                  key={r.key}
                  style={{
                    display: 'flex',
                    alignItems: 'center',
                    height: LINE_H,
                    background: hi ? rgba(COLOR.accent, 0.12) : t.bg,
                    borderLeft: `2px solid ${
                      hi ? COLOR.accent : r.tone === 'del' ? rgba(COLOR.accentRed, 0.6) : r.tone === 'add' || r.tone === 'new' ? rgba(COLOR.accentGreen, 0.6) : 'transparent'
                    }`,
                    opacity: r.tone === 'plain' ? 1 : diffIn,
                  }}
                >
                  <span
                    style={{
                      width: 44,
                      flexShrink: 0,
                      textAlign: 'right',
                      paddingRight: 12,
                      fontFamily: FONT.mono,
                      fontSize: 12,
                      color: hi ? COLOR.accent : t.no,
                    }}
                  >
                    {r.no}
                  </span>
                  <span
                    style={{
                      fontFamily: FONT.mono,
                      fontSize: 15,
                      whiteSpace: 'pre',
                      color: t.fg,
                    }}
                  >
                    {r.tone === 'del' || r.tone === 'add' ? r.text : tokenize(r.text, file.lang)}
                  </span>
                </div>
              );
            })}
          </div>

          {/* diff 的操作条 */}
          {diff && !diff.resolved ? (
            <div
              style={{
                width: 150,
                flexShrink: 0,
                display: 'flex',
                flexDirection: 'column',
                gap: 8,
                padding: 12,
                borderLeft: `1px solid ${COLOR.border}`,
                background: COLOR.surface2,
                opacity: diffIn,
              }}
            >
              <div style={{fontSize: 12, color: COLOR.textFaint, lineHeight: 1.5}}>
                AI 改动了这个文件
              </div>
              <div
                style={{
                  padding: '7px 0',
                  borderRadius: 7,
                  textAlign: 'center',
                  fontSize: 13,
                  color: COLOR.accentGreen,
                  background: rgba(COLOR.accentGreen, 0.14),
                  border: `1px solid ${rgba(COLOR.accentGreen, 0.45)}`,
                }}
              >
                接受
              </div>
              <div
                style={{
                  padding: '7px 0',
                  borderRadius: 7,
                  textAlign: 'center',
                  fontSize: 13,
                  color: COLOR.textDim,
                  border: `1px solid ${COLOR.border}`,
                }}
              >
                拒绝
              </div>
            </div>
          ) : null}
        </div>

        {/* 状态栏 */}
        <div
          style={{
            height: 30,
            flexShrink: 0,
            display: 'flex',
            alignItems: 'center',
            justifyContent: 'space-between',
            padding: '0 18px',
            background: rgba(COLOR.accent, 0.18),
            fontFamily: FONT.mono,
            fontSize: 12,
            color: COLOR.accent,
          }}
        >
          <span>main*</span>
          <span>
            Ln {state.line || 1}, Col 1 · {file.lang === 'ts' ? 'TypeScript' : 'Lua'} · UTF-8
          </span>
        </div>
      </div>

      {/* 右侧浮卡：AI 这次调了什么 */}
      <div
        style={{
          width: 250,
          padding: 18,
          borderRadius: 14,
          background: COLOR.bgSoft,
          border: `1.5px solid ${COLOR.border}`,
          opacity: callIn,
          transform: `translateY(${Math.round((1 - callIn) * 8)}px)`,
        }}
      >
        <div style={{fontSize: 11, letterSpacing: 1.5, color: COLOR.textFaint}}>
          AI 调用
        </div>
        <div
          style={{
            marginTop: 8,
            fontFamily: FONT.mono,
            fontSize: 19,
            fontWeight: 600,
            color: call?.tool === 'write_file' ? COLOR.accentWarm : COLOR.accent,
          }}
        >
          {call?.tool ?? '—'}
        </div>
        <div
          style={{
            marginTop: 10,
            fontFamily: FONT.mono,
            fontSize: 13,
            lineHeight: 1.6,
            color: COLOR.textDim,
            wordBreak: 'break-all',
          }}
        >
          {call?.args ?? ''}
        </div>
        <div
          style={{
            marginTop: 14,
            paddingTop: 12,
            borderTop: `1px solid ${COLOR.border}`,
            fontSize: 13,
            lineHeight: 1.7,
            color: COLOR.textFaint,
          }}
        >
          {call?.tool === 'write_file'
            ? '改动先进 diff，你点接受才落盘'
            : '把编辑器带到这个文件的这一行'}
        </div>
      </div>
    </div>
  );
};

const Tab: React.FC<{name: string; on: boolean}> = ({name, on}) => (
  <div
    style={{
      display: 'flex',
      alignItems: 'center',
      padding: '0 18px',
      fontFamily: FONT.mono,
      fontSize: 13,
      color: on ? COLOR.text : COLOR.textFaint,
      background: on ? COLOR.bgSoft : 'transparent',
      borderRight: `1px solid ${COLOR.border}`,
      borderTop: `2px solid ${on ? COLOR.accent : 'transparent'}`,
    }}
  >
    {name}
  </div>
);
