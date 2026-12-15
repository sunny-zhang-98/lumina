// lua 包装。
//
//   ① 一条长管道，写规则拦它 —— 正则写不出来
//   ② 包成 lua，只露一个参数
//   ③ 几个总是一起跑的命令，合成一个
//   ④ 包装好的安全调用，在模式里直接放行

import React from 'react';
import {AbsoluteFill, useCurrentFrame} from 'remotion';
import {LuaPack} from '../components/LuaPack';
import {EMPTY_PACK, reduce, STEP} from '../components/luaPackActions';
import {StorySfx} from '../components/StorySfx';
import {COLOR, FONT} from '../theme';
import {makeStory} from '../story';

export const LUAPACK_STORY = makeStory(EMPTY_PACK, reduce, [
  {
    dur: 300,
    action: {type: 'go', step: STEP.rule},
  },
  {
    dur: 300,
    action: {type: 'go', step: STEP.pack},
  },
  {
    dur: 280,
    action: {type: 'go', step: STEP.combine},
  },
  {
    dur: 270,
    action: {type: 'go', step: STEP.pass},
  },
  {dur: 180, action: {type: 'go', step: STEP.outro}},
]);

export const LUAPACK_DEMO_FRAMES = LUAPACK_STORY.frames;

export const LuaPackDemo: React.FC = () => {
  const frame = useCurrentFrame();
  const state = LUAPACK_STORY.state(frame);

  return (
    <AbsoluteFill
      style={{backgroundColor: COLOR.bg, color: COLOR.text, fontFamily: FONT.family}}
    >
      <LuaPack state={state} time={frame} />
      <StorySfx story={LUAPACK_STORY} />
    </AbsoluteFill>
  );
};
