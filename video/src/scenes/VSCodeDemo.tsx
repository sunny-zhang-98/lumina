import React from 'react';
import {AbsoluteFill, interpolate, useCurrentFrame} from 'remotion';
import {COLOR, EASE, FONT} from '../theme';
import {VSCodePanel} from '../components/VSCodePanel';
import {StorySfx} from '../components/StorySfx';
import {EMPTY_VSCODE, reduce, type Hunk} from '../components/vscodeActions';
import {makeStory} from '../story';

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

export const VSCODE_STORY = makeStory(EMPTY_VSCODE, reduce, [
  {dur: 90},
  {
    dur: 60,
    action: {type: 'open', file: 'codeColor.tsx', line: 12},
    delay: 8,
  },
  {dur: 80},
  {
    dur: 50,
    action: {type: 'open', file: 'vscodeActions.ts', line: 14},
    delay: 8,
  },
  {dur: 70},
  {
    dur: 40,
    action: {type: 'edit', file: 'vscodeActions.ts', hunks: HUNKS},
    delay: 8,
  },
  {dur: 90},
  {dur: 40, action: {type: 'accept'}},
  {dur: 80},
]);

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

      <StorySfx story={VSCODE_STORY} />
    </AbsoluteFill>
  );
};
