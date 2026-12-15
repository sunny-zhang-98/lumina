import React from 'react';
import {AbsoluteFill, interpolate, useCurrentFrame} from 'remotion';
import {COLOR, EASE, FONT} from '../theme';
import {StorySfx} from '../components/StorySfx';
import {PolicyBoard} from '../components/PolicyBoard';
import {
  EMPTY_POLICY,
  reduce,
  type PolicyAction,
  type PolicyState,
} from '../components/policyState';
import type {Board} from '../components/policyState';
import {makeStory} from '../story';

// 演示：一个模式就是一个工具集，每个工具单独挂策略。
// 这张表是配置结果；点进一行才看到脚本，跑一次才看到裁决。

const BOARD: Board = {
  mode: '审核编辑',
  danger: ['rm-rf', 'env-guard'],
  tools: [
    {
      tool: 'fs.run_command',
      desc: '执行 shell 命令',
      autoRun: false,
      blacklist: ['no-rm', 'block-publish'],
      whitelist: [],
    },
    {
      tool: 'fs.read_file',
      desc: '读取文件',
      autoRun: true,
      blacklist: ['block-secret'],
      whitelist: [],
    },
    {
      tool: 'fs.write_file',
      desc: '修改文件',
      autoRun: false,
      blacklist: [],
      whitelist: ['src-guard'],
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

export const BOARD_STORY = makeStory<PolicyState, PolicyAction>(EMPTY_POLICY, reduce, [
  {
    dur: 40,
    action: {type: 'load', board: BOARD},
  },
  {dur: 56},
  {
    dur: 54,
    action: {type: 'focus', tool: 'fs.run_command'},
  },
  {dur: 50},
  {
    dur: 50,
    action: {type: 'focus', tool: 'frontend.build'},
  },
  {dur: 64},
]);

export const BOARD_DEMO_FRAMES = BOARD_STORY.frames;

const clamp = {extrapolateLeft: 'clamp', extrapolateRight: 'clamp'} as const;

export const BoardDemo: React.FC = () => {
  const frame = useCurrentFrame();
  const state = BOARD_STORY.state(frame);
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
          PolicyBoard · 每个工具都能配三种策略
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
        {state.board ? (
          <PolicyBoard
            board={state.board}
            time={frame}
            focus={state.focus}
          />
        ) : null}
      </div>

      <StorySfx story={BOARD_STORY} />
    </AbsoluteFill>
  );
};
