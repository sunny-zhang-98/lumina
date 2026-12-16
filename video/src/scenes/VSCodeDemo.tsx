import React from 'react';
import {AbsoluteFill, interpolate, useCurrentFrame} from 'remotion';
import {COLOR, EASE, FONT} from '../theme';
import {VSCodePanel} from '../components/VSCodePanel';
import {StorySfx} from '../components/StorySfx';
import {
  EMPTY_VSCODE,
  reduce,
  type Hunk,
  type VSCodeAction,
  type VSCodeState,
} from '../components/vscodeActions';
import {makeStory, pause, type ActionDef} from '../timeline/timeline';

// 演示：VS Code 编辑插件。
// 一条线走完两个能力 —— open（带你去某文件某行）、write_file（改动出 diff 等你确认）。

const HUNKS: Hunk[] = [
  {
    start: 11,
    remove: ['  current: string;'],
    add: ['  /** 当前打开的文件 */', '  current: string;'],
  },
  {
    start: 14,
    remove: [],
    add: ['  call?: AICall;'],
  },
];

// 没有 delay：生效帧 = 步末，原来那 8 帧并进 frames 里。
export const VSCODE_DEFS: Partial<Record<VSCodeAction['type'], ActionDef<VSCodeAction>>> = {
  open: {frames: 0, sfx: null},
  edit: {frames: 0, sfx: 'click'},
  accept: {frames: 0, sfx: null},
  reject: {frames: 0, sfx: null},
};

export const VSCODE_STORY = makeStory<VSCodeState, VSCodeAction>(
  EMPTY_VSCODE,
  reduce,
  VSCODE_DEFS,
  [
    pause(90, {id: 'lead'}),
    {id: 'open1', frames: 68, type: 'open', file: 'codeColor.tsx', line: 12},
    pause(80, {id: 'gap1'}),
    {id: 'open2', frames: 58, type: 'open', file: 'vscodeActions.ts', line: 14},
    pause(70, {id: 'gap2'}),
    {id: 'edit', frames: 48, type: 'edit', file: 'vscodeActions.ts', hunks: HUNKS},
    pause(90, {id: 'gap3'}),
    {id: 'accept', frames: 40, type: 'accept'},
    pause(80, {id: 'tail'}),
  ],
);

export const VSCODE_DEMO_FRAMES = VSCODE_STORY.frames;

const clamp = {extrapolateLeft: 'clamp', extrapolateRight: 'clamp'} as const;

export const VSCodeDemo: React.FC = () => {
  const frame = useCurrentFrame();
  const state = VSCODE_STORY.state(frame);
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
        <div style={{fontSize: 34, fontWeight: 700, letterSpacing: 1}}>
          VS Code 编辑插件
        </div>
        <div style={{fontSize: 20, color: COLOR.textFaint, fontFamily: FONT.mono}}>
          open_file · write_file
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
        <VSCodePanel state={state} time={frame} />
      </div>

      <StorySfx story={VSCODE_STORY} defs={VSCODE_DEFS} />
    </AbsoluteFill>
  );
};
