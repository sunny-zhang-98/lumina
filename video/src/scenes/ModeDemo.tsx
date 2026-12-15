import React from 'react';
import {AbsoluteFill, interpolate, useCurrentFrame} from 'remotion';
import {COLOR, EASE, FONT} from '../theme';
import {ModeBar, type ModeState} from '../components/ModeBar';
import {StorySfx} from '../components/StorySfx';
import {EMPTY_MODES, reduce, type ModeAction} from '../components/modeActions';
import {makeStory} from '../story';

// 演示：四个模式，一次只有一个在跑。
// 切走的不清空，挂个「缓存有效」；切回来还是原样。
// 画面 = f(story, time)：谁在跑、谁在待命、谁有缓存全写在 step 里。

const MODES = [
  {
    id: 'ro',
    name: '只读调查',
    tools: ['read_file', 'grep', 'glob', 'git_log'],
  },
  {
    id: 'edit',
    name: '审核编辑',
    tools: ['edit_file', 'apply_patch', 'run_command'],
  },
  {
    id: 'auto',
    name: '自动开发',
    tools: ['edit_file', 'run_command', 'run_test', 'fetch'],
  },
  {
    id: 'sink',
    name: '沉淀流程',
    tools: ['lua_add', 'lua_edit', 'lua_list'],
  },
];

const STORY = makeStory<ModeState, ModeAction>(EMPTY_MODES, reduce, [
  ...MODES.map((m, i) => ({
    dur: 18,
    action: {type: 'add' as const, mode: m},
  })),
  {
    dur: 60,
    action: {type: 'activate', id: 'edit'},
  },
  {
    dur: 80,
    action: {type: 'activate', id: 'auto'},
  },
  {
    dur: 80,
    action: {type: 'activate', id: 'ro'},
  },
  {dur: 70, action: {type: 'activate', id: 'sink'}},
]);

export const MODE_DEMO_FRAMES = STORY.frames;

const clamp = {extrapolateLeft: 'clamp', extrapolateRight: 'clamp'} as const;

export const ModeDemo: React.FC = () => {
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
        <div style={{fontSize: 34, fontWeight: 700, letterSpacing: 1}}>模式切换</div>
        <div style={{fontSize: 20, color: COLOR.textFaint, fontFamily: FONT.mono}}>
          ModeBar · 工具集 · 动作驱动
        </div>
      </div>

      <div style={{flex: 1, display: 'flex', alignItems: 'center'}}>
        <ModeBar state={state} time={frame} />
      </div>

      <StorySfx story={STORY} />
    </AbsoluteFill>
  );
};
