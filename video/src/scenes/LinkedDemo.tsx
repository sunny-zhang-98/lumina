import React from 'react';
import {AbsoluteFill, interpolate, useCurrentFrame} from 'remotion';
import {COLOR, EASE, FONT} from '../theme';
import {PolicyBoard} from '../components/PolicyBoard';
import {PolicyEditor} from '../components/PolicyEditor';
import {PolicyPipeline} from '../components/PolicyPipeline';
import {StorySfx} from '../components/StorySfx';
import {
  EMPTY_POLICY,
  reduce as reducePolicy,
  type Board,
} from '../components/policyState';
import type {EditorPolicy} from '../components/policyKinds';
import {makeStory} from '../story';

// 三层串成一条线：总览里挑一个工具 → 看它的 Lua → 发一次调用看怎么被判。
// 三层共用 policyState 一份状态，view 走 board → editor → pipeline。

const NO_RM = [
  'function check(params)',
  '  local cmd = params.cmd or ""',
  '  if cmd:match("rm%s+%-rf") then',
  '    return "deny: 递归删除"',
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
    bornFrame: 3,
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
    bornFrame: 6,
    script: NO_RM,
  },
];

const BOARD: Board = {
  mode: '审核编辑',
  danger: ['rm-rf'],
  tools: [
    {
      tool: 'fs.run_command',
      desc: '执行 shell 命令',
      autoRun: true,
      blacklist: ['block-publish', 'block-secret', 'no-rm'],
      whitelist: [],
    },
    {
      tool: 'git.commit',
      desc: '提交改动',
      autoRun: false,
      blacklist: ['block-publish'],
      whitelist: [],
    },
    {
      tool: 'frontend.build',
      desc: '前端构建与测试',
      autoRun: true,
      blacklist: [],
      whitelist: ['build-ok', 'test-ok'],
    },
  ],
};

const STORY = makeStory(EMPTY_POLICY, reducePolicy, [
  {
    dur: 80,
    action: {type: 'load', board: BOARD},
  },
  {
    dur: 50,
    action: {type: 'focus', tool: 'fs.run_command'},
  },
  {
    dur: 60,
    action: {
      type: 'edit',
      action: {
        type: 'open',
        tool: 'fs.run_command',
        policies: POLICIES,
        order: ['block-publish', 'block-secret', 'no-rm'],
        tab: 'blacklist',
        sel: 'no-rm',
      },
    },
  },
  {
    dur: 40,
    action: {type: 'edit', action: {type: 'cursor', line: 2}},
  },
  {
    dur: 50,
    action: {type: 'edit', action: {type: 'cursor', line: 3}},
  },
  {
    dur: 20,
    action: {
      type: 'run',
      run: {
        call: {tool: 'fs.run_command', args: '$ rm -rf build', autoRun: true},
        danger: [
          {
            policy: 'rm-rf',
            snippet: 'if cmd:match("rm%s+%-rf") then return "risky: 递归删除" end',
          },
        ],
        chain: [
          {
            policy: 'block-publish',
            snippet: 'if cmd:match("npm publish") then return "deny" end',
          },
          {
            policy: 'block-secret',
            snippet: 'if path:match("%.env") then return "deny" end',
          },
          {
            policy: 'no-rm',
            snippet: 'if cmd:match("rm%s+%-rf") then return "deny: 递归删除" end',
          },
        ],
        side: 'blacklist',
        steps: [
          {kind: 'enter', at: 0},
          {kind: 'fork', at: 20, autoRun: true},
          {
            kind: 'danger',
            at: 44,
            policy: 'rm-rf',
            verdict: 'risky',
            reason: '递归删除',
            stop: true,
          },
          {
            kind: 'chain',
            at: 84,
            side: 'blacklist',
            policy: 'block-publish',
            verdict: 'pass',
          },
          {
            kind: 'chain',
            at: 120,
            side: 'blacklist',
            policy: 'block-secret',
            verdict: 'pass',
          },
          {
            kind: 'chain',
            at: 156,
            side: 'blacklist',
            policy: 'no-rm',
            verdict: 'deny',
            reason: '递归删除',
            stops: true,
          },
          {
            kind: 'merge',
            at: 200,
            decision: 'deny',
            reason: '黑名单一条 deny —— 拒绝优先于危险，结论是拒绝',
          },
        ],
      },
    },
  },
  {dur: 20},
  {dur: 44},
  {dur: 72},
  {dur: 44},
  {dur: 130},
]);

export const LINKED_DEMO_FRAMES = STORY.frames;

const clamp = {extrapolateLeft: 'clamp', extrapolateRight: 'clamp'} as const;

export const LinkedDemo: React.FC = () => {
  const frame = useCurrentFrame();
  const state = STORY.state(frame);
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
        <div style={{fontSize: 34, fontWeight: 700, letterSpacing: 1}}>工具策略</div>
        <div style={{fontSize: 20, color: COLOR.textFaint, fontFamily: FONT.mono}}>
          Board → Editor → Pipeline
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
        <div style={{width: 1600}}>
          {state.view === 'board' && state.board ? (
            <PolicyBoard
              board={state.board}
              time={frame}
              focus={state.focus}
            />
          ) : null}

          {state.view === 'editor' ? (
            <PolicyEditor state={state.editor} time={frame} />
          ) : null}

          {state.view === 'pipeline' && state.run ? (
            <PolicyPipeline run={state.run} time={frame} />
          ) : null}
        </div>
      </div>

      <StorySfx story={STORY} />
    </AbsoluteFill>
  );
};
