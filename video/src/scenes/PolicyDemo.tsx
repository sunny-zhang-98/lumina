import React from 'react';
import {AbsoluteFill, interpolate, useCurrentFrame} from 'remotion';
import {COLOR, EASE, FONT} from '../theme';
import {StorySfx} from '../components/StorySfx';
import {PolicyPipeline} from '../components/PolicyPipeline';
import {
  EMPTY_POLICY,
  reduce,
  type PolicyAction,
  type PolicyState,
} from '../components/policyState';
import {makeStory} from '../story';

// 演示：同一个调用跑两遍。
//   第一遍 auto_run=false → 白名单「任一 pass」+ danger 命中 → 升级成询问
//   第二遍 auto_run=true  → 黑名单「全票 pass」，走到第三条 deny → 拒绝

const CALL = {
  tool: 'fs.run_command',
  args: '$ rm -rf build',
  autoRun: false,
};

const DANGER = [
  {
    policy: 'rm-rf',
    snippet: 'if cmd:match("rm%s+%-rf") then return "risky: 递归删除" end',
  },
];

const WHITELIST = [
  {policy: 'build-test', snippet: 'if cmd:match("^cargo ") then return "pass" end'},
  {policy: 'src-guard', snippet: 'if cmd:match("^git ") then return "pass" end'},
];

const BLACKLIST = [
  {policy: 'block-publish', snippet: 'if cmd:match("npm publish") then return "deny" end'},
  {policy: 'block-secret', snippet: 'if cmd:match("%.env") then return "deny" end'},
  {policy: 'no-rm', snippet: 'if cmd:match("rm%s+%-rf") then return "deny: 递归删除" end'},
];

const STORY = makeStory<PolicyState, PolicyAction>(EMPTY_POLICY, reduce, [
  {
    dur: 20,
    action: {
      type: 'run',
      run: {
        call: CALL,
        danger: DANGER,
        chain: WHITELIST,
        side: 'whitelist',
        steps: [
          {kind: 'enter', at: 0},
          {kind: 'fork', at: 20, autoRun: false},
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
            at: 88,
            side: 'whitelist',
            policy: 'build-test',
            verdict: 'pass',
            stops: true,
          },
          {
            kind: 'merge',
            at: 128,
            decision: 'ask',
            danger: true,
            reason: '白名单 pass 本可执行，但 danger 命中 —— 升级为危险询问',
          },
        ],
      },
    },
  },

  // 停顿步：只推进时间（hold: 0 保住原来的节奏）\n  {dur: 38, hold: 0},
  {dur: 44, hold: 0},
  {dur: 40, hold: 0},
  {dur: 70, hold: 0},

  {
    dur: 20,
    action: {
      type: 'run',
      run: {
        call: {...CALL, autoRun: true},
        danger: DANGER,
        chain: BLACKLIST,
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
          {kind: 'chain', at: 84, side: 'blacklist', policy: 'block-publish', verdict: 'pass'},
          {kind: 'chain', at: 120, side: 'blacklist', policy: 'block-secret', verdict: 'pass'},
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

  {dur: 78, hold: 0},
  {dur: 36, hold: 0},
  {dur: 38, hold: 0},
  {dur: 42, hold: 0},
  {dur: 46, hold: 0},
]);

export const POLICY_DEMO_FRAMES = STORY.frames;

const clamp = {extrapolateLeft: 'clamp', extrapolateRight: 'clamp'} as const;

export const PolicyDemo: React.FC = () => {
  const frame = useCurrentFrame();
  const state = STORY.state(frame);
  const titleIn = interpolate(frame, [0, 20], [0, 1], {...clamp, easing: EASE.out});

  return (
    <AbsoluteFill
      style={{
        backgroundColor: COLOR.bg,
        fontFamily: FONT.family,
        color: COLOR.text,
        padding: 80,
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
          PolicyPipeline · danger / blacklist / whitelist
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
        {state.run ? <PolicyPipeline run={state.run} time={frame} /> : null}
      </div>

      <StorySfx story={STORY} />
    </AbsoluteFill>
  );
};
