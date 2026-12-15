import React from 'react';
import {AbsoluteFill, interpolate, useCurrentFrame} from 'remotion';
import {COLOR, EASE, FONT} from '../theme';
import {StorySfx} from '../components/StorySfx';
import {PolicyEditor} from '../components/PolicyEditor';
import {EMPTY_EDITOR, type EditorPolicy, type EditorState} from '../components/policyKinds';
import {reduce, type EditorAction} from '../components/editorActions';
import {makeStory} from '../story';

// 演示：策略不是一个开关，是一段 Lua。
// 看脚本 → 新建一条 → 挂到工具上 → 调执行顺序。

const NO_RM = [
  'function check(params)',
  '  local cmd = params.cmd or ""',
  '  if cmd:match("rm%s+%-rf") then',
  '    return "deny: 递归删除"',
  '  end',
  '  return "pass"',
  'end',
];

const NO_ENV = [
  'function check(params)',
  '  local path = params.path or ""',
  '  if path:match("%.env$") then',
  '    return "deny: 读取 .env"',
  '  end',
  '  return "pass"',
  'end',
];

const POLICIES: EditorPolicy[] = [
  {
    name: 'block-publish',
    kind: 'blacklist',
    bound: true,
    bornFrame: 0,
    script: [
      'function check(params)',
      '  local cmd = params.cmd or ""',
      '  if cmd:match("npm publish") then',
      '    return "deny: 禁止发布"',
      '  end',
      '  return "pass"',
      'end',
    ],
  },
  {
    name: 'block-secret',
    kind: 'blacklist',
    bound: true,
    bornFrame: 5,
    script: [
      'function check(params)',
      '  local path = params.path or ""',
      '  if path:match("%.env$") then',
      '    return "deny: 敏感文件"',
      '  end',
      '  return "pass"',
      'end',
    ],
  },
  {
    name: 'no-rm',
    kind: 'blacklist',
    bound: true,
    bornFrame: 10,
    script: NO_RM,
  },
];

export const EDITOR_STORY = makeStory<EditorState, EditorAction>(EMPTY_EDITOR, reduce, [
  {
    dur: 40,
    action: {
      type: 'open',
      tool: 'fs.run_command',
      policies: POLICIES,
      order: ['block-publish', 'block-secret', 'no-rm'],
      tab: 'blacklist',
      sel: 'no-rm',
    },
  },
  {dur: 60, hold: 0},
  {dur: 30, hold: 0},

  // 讲 no-rm 那 7 行，每行停 22 帧
  ...NO_RM.map((_, i) => ({
    dur: 22,
    hold: 0,
    action: {type: 'cursor' as const, line: i},
  })),

  {
    dur: 68,
    action: {type: 'create', policy: {name: 'no-env', kind: 'blacklist', script: NO_ENV}},
  },
  {dur: 32, action: {type: 'bind', name: 'no-env'}},
  {
    dur: 62,
    action: {type: 'move', name: 'no-env', dir: 'up'},
  },
]);

export const EDITOR_DEMO_FRAMES = EDITOR_STORY.frames;

const clamp = {extrapolateLeft: 'clamp', extrapolateRight: 'clamp'} as const;

export const EditorDemo: React.FC = () => {
  const frame = useCurrentFrame();
  const state = EDITOR_STORY.state(frame);
  const titleIn = interpolate(frame, [0, 20], [0, 1], {...clamp, easing: EASE.out});

  return (
    <AbsoluteFill
      style={{
        backgroundColor: COLOR.bg,
        fontFamily: FONT.family,
        color: COLOR.text,
        padding: 70,
      }}
    >
      <div
        style={{
          display: 'flex',
          alignItems: 'baseline',
          gap: 22,
          opacity: titleIn,
          transform: `translateY(${Math.round((1 - titleIn) * 8)}px)`,
        }}
      >
        <div style={{fontSize: 34, fontWeight: 700, letterSpacing: 1}}>策略编辑</div>
        <div style={{fontSize: 20, color: COLOR.textFaint, fontFamily: FONT.mono}}>
          PolicyEditor · 一个工具挂多条 Lua 规则
        </div>
      </div>

      <div
        style={{
          flex: 1,
          display: 'flex',
          alignItems: 'center',
          justifyContent: 'center',
        }}
      >
        <PolicyEditor state={state} time={frame} />
      </div>

      <StorySfx story={EDITOR_STORY} />
    </AbsoluteFill>
  );
};
