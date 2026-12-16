// 给业务前端接 AI：一个 npm 包，把页面上的表单变成工具。
//
//   ① npm i → definePlugin 一个工具定义（简写 / 预览 / 审核归属 / 视图渲染）
//   ② 页面连到 Lumina → 每个标签页一份实例 → 在模式里勾上
//   ③ 跑一遍：量化研究 —— 查因子 → 裁冲突 → 生成策略与回测
//   ④ 快切：筛股票 / 打开数据 / 写方案 / 拆调仓 / 起产品名

import React from 'react';
import {AbsoluteFill, useCurrentFrame} from 'remotion';
import {TOOLSPEC_FRAMES, ToolSpec} from '../components/ToolSpec';
import {ToolSdk} from '../components/ToolSdk';
import {StorySfx} from '../components/StorySfx';
import {COLOR, FONT} from '../theme';
import {makeStory, pause} from '../timeline/timeline';
import {
  CASES_FRAMES,
  NPM_FRAMES,
  OUTRO_FRAMES,
  W_CONNECT_FRAMES,
  W_MODE_FRAMES,
  W_TABS_FRAMES,
  W_WORLD_FRAMES,
} from '../components/toolSdkSegs';
import {
  BUILD_FRAMES,
  COMPOSE_FRAMES,
  LOOKUP_FRAMES,
} from '../components/quantSegs';

export const TOOLSDK_STORY = makeStory(null, (s) => s, {}, [
  pause(NPM_FRAMES, {id: 'npm'}),
  pause(TOOLSPEC_FRAMES, {id: 'define'}),
  pause(W_WORLD_FRAMES, {id: 'world'}),
  pause(W_CONNECT_FRAMES, {id: 'connect'}),
  pause(W_TABS_FRAMES, {id: 'tabs'}),
  pause(W_MODE_FRAMES, {id: 'mode'}),
  pause(LOOKUP_FRAMES, {id: 'lookup'}),
  pause(COMPOSE_FRAMES, {id: 'compose'}),
  pause(BUILD_FRAMES, {id: 'build'}),
  pause(CASES_FRAMES, {id: 'cases'}),
  pause(OUTRO_FRAMES, {id: 'outro'}),
]);

export const TOOLSDK_DEMO_FRAMES = TOOLSDK_STORY.frames;

export const ToolSdkDemo: React.FC = () => {
  const frame = useCurrentFrame();
  const seg = TOOLSDK_STORY.now(frame);
  const id = (seg.step as unknown as {id: string}).id;

  return (
    <AbsoluteFill style={{backgroundColor: COLOR.bg, color: COLOR.text, fontFamily: FONT.family}}>
      {id === 'define' ? <ToolSpec t={seg.d} /> : <ToolSdk seg={id} t={seg.d} />}
      <StorySfx story={TOOLSDK_STORY} defs={{}} />
    </AbsoluteFill>
  );
};
