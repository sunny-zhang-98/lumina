// 片尾：还有灵感没落地 → 缺一份动力 → 所以开源。
//
// 三句逐行说出，最后定格项目名、logo 和地址。

import React from 'react';
import {AbsoluteFill, interpolate, useCurrentFrame} from 'remotion';
import {LogoMark} from '../components/LogoMark';
import {COLOR, EASE, FONT} from '../theme';
import {makeStory, pause, type ActionDef} from '../timeline/timeline';
import {StorySfx} from '../components/StorySfx';

const CLAMP = {extrapolateLeft: 'clamp', extrapolateRight: 'clamp'} as const;

const ease = (t: number, a: number, b: number) =>
  interpolate(t, [a, b], [0, 1], {...CLAMP, easing: EASE.out});

const LINES = [
  '关于这个项目，我还有很多灵感和设计没有落地',
  '我想实现它们，但我缺一份支撑我做下去的动力',
  '所以我把它开源出来，希望得到大家的认可和支持',
  '也想找到志同道合的朋友，一起把它做得更好',
];

// 原来是手写绝对帧（T_LINE / T_DIM / T_FINAL），现在改回 story：
// 三句逐行 → 变暗 → 定格。步骤 id 就是组件查询的入口。
type Action = {type: 'go'};

const OUTRO_DEFS: Partial<Record<Action['type'], ActionDef<Action>>> = {
  go: {frames: 0, sfx: null},
};

export const OUTRO_STORY = makeStory<null, Action>(null, (s) => s, OUTRO_DEFS, [
  {id: 'line0', frames: 40, type: 'go'},
  {id: 'line1', frames: 40, type: 'go'},
  {id: 'line2', frames: 40, type: 'go'},
  {id: 'line3', frames: 40, type: 'go'},
  pause(20, {id: 'dim'}),
  pause(40, {id: 'final'}),
]);

export const OUTRO_DEMO_FRAMES = OUTRO_STORY.frames;

export const OutroDemo: React.FC = () => {
  const frame = useCurrentFrame();

  const fadeIn = interpolate(frame, [0, 20], [0, 1], CLAMP);
  const dim = OUTRO_STORY.at('dim');
  const fin = OUTRO_STORY.at('final');
  const linesOp = 1 - 0.82 * ease(frame, dim.from, dim.to);
  const finalOp = ease(frame, fin.from, fin.to);

  return (
    <AbsoluteFill style={{backgroundColor: COLOR.bg, opacity: fadeIn}}>
      <div
        style={{
          position: 'absolute',
          left: 0,
          right: 0,
          top: 140,
          display: 'flex',
          flexDirection: 'column',
          alignItems: 'center',
          gap: 32,
          opacity: linesOp,
        }}
      >
        {LINES.map((line, i) => {
          const at = OUTRO_STORY.at(`line${i}`);
          const a = ease(frame, at.from, at.to);
          return (
            <div
              key={line}
              style={{
                fontSize: 44,
                lineHeight: 1.4,
                color: COLOR.text,
                opacity: a,
                transform: `translateY(${Math.round((1 - a) * 10)}px)`,
              }}
            >
              {line}
            </div>
          );
        })}
      </div>

      <div
        style={{
          position: 'absolute',
          left: 0,
          right: 0,
          top: 540,
          display: 'flex',
          justifyContent: 'center',
          alignItems: 'center',
          gap: 44,
        }}
      >
        <LogoMark size={240} t={frame - fin.from} />

        <div style={{opacity: finalOp}}>
          <div
            style={{
              fontFamily: FONT.family,
              fontSize: 92,
              fontWeight: 700,
              letterSpacing: 6,
              color: COLOR.text,
              transform: `translateY(${Math.round((1 - finalOp) * 12)}px)`,
            }}
          >
            Lumina
          </div>
          <div
            style={{
              marginTop: 12,
              fontFamily: FONT.mono,
              fontSize: 28,
              color: COLOR.textDim,
            }}
          >
            github.com/sunny-zhang-98/lumina
          </div>
        </div>
      </div>
      <StorySfx story={OUTRO_STORY} defs={OUTRO_DEFS} />
    </AbsoluteFill>
  );
};
