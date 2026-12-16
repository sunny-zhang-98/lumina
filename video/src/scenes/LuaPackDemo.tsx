// lua 包装（量化平台 · 浏览器自动化）。
//
//   ① 一串浏览器命令，写规则拦它 —— 正则写不出来
//   ② 五步写进一个 lua，注册成工具，只露 keyword / limit
//   ③ 包装好的安全调用，在模式里直接放行

import React from 'react';
import {AbsoluteFill, useCurrentFrame} from 'remotion';
import {LuaPack} from '../components/LuaPack';
import {EMPTY_PACK, reduce, STEP} from '../components/luaPackActions';
import {StorySfx} from '../components/StorySfx';
import {COLOR, FONT} from '../theme';
import {makeStory, type ActionDef} from '../timeline/timeline';
import type {LuaPackState, PackAction} from '../components/luaPackActions';

export const LUAPACK_DEFS: Partial<Record<PackAction['type'], ActionDef<PackAction>>> = {
  go: {frames: 0, sfx: null},
};

export const LUAPACK_STORY = makeStory<LuaPackState, PackAction>(
  EMPTY_PACK,
  reduce,
  LUAPACK_DEFS,
  [
    {id: 'rule', frames: 3 * 30, type: 'go', step: STEP.rule},
    {id: 'pack', frames: 3 * 30, type: 'go', step: STEP.pack},
    {id: 'pass', frames: 3 * 30, type: 'go', step: STEP.pass},
    {id: 'outro', frames: 3 * 30, type: 'go', step: STEP.outro},
  ],
);

export const LUAPACK_DEMO_FRAMES = LUAPACK_STORY.frames;

export const LuaPackDemo: React.FC = () => {
  const frame = useCurrentFrame();
  const state = LUAPACK_STORY.state(frame);

  return (
    <AbsoluteFill
      style={{backgroundColor: COLOR.bg, color: COLOR.text, fontFamily: FONT.family}}
    >
      <LuaPack state={state} time={frame} />
      <StorySfx story={LUAPACK_STORY} defs={LUAPACK_DEFS} />
    </AbsoluteFill>
  );
};
