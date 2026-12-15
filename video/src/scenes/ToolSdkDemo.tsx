// 给业务前端接 AI：一个 npm 包，把页面上的表单变成工具。
//
//   ① npm i → definePlugin 一个工具定义（简写 / 预览 / 审核归属 / 视图渲染）
//   ② 页面连到 Lumina → 每个标签页一份实例 → 在模式里勾上
//   ③ MCP 的反例：一个服务，多个 Agent 去连它
//   ④ 跑一遍：预览 → 业务系统审核 → 值落进表单 → 提交 → 回执
//   ⑤ 看当前内容 → 三条建议 → 改写
//   ⑥ 快切：筛数据 / 打开内容 / 文案 / 大纲 / 钩子

import React from 'react';
import {AbsoluteFill, useCurrentFrame} from 'remotion';
import {ToolSdk} from '../components/ToolSdk';
import {StorySfx} from '../components/StorySfx';
import {EMPTY_SDK, reduce, STEP} from '../components/toolSdkActions';
import {COLOR, FONT} from '../theme';
import {makeStory} from '../story';

export const TOOLSDK_STORY = makeStory(EMPTY_SDK, reduce, [
  {dur: 100, action: {type: 'go', step: STEP.npm}},
  {
    dur: 420,
    action: {type: 'go', step: STEP.define},
  },
  {dur: 110, action: {type: 'go', step: STEP.world}},
  {
    dur: 180,
    action: {type: 'go', step: STEP.connect},
  },
  {dur: 200, action: {type: 'go', step: STEP.tabs}},
  {dur: 150, action: {type: 'go', step: STEP.mode}},
  {dur: 230, action: {type: 'go', step: STEP.mcp}},
  {dur: 620, action: {type: 'go', step: STEP.run}},
  {dur: 520, action: {type: 'go', step: STEP.peek}},
  {
    dur: 560,
    action: {type: 'go', step: STEP.cases},
  },
  {dur: 170, action: {type: 'go', step: STEP.outro}},
]);

export const TOOLSDK_DEMO_FRAMES = TOOLSDK_STORY.frames;

export const ToolSdkDemo: React.FC = () => {
  const frame = useCurrentFrame();
  const state = TOOLSDK_STORY.state(frame);

  return (
    <AbsoluteFill style={{backgroundColor: COLOR.bg, color: COLOR.text, fontFamily: FONT.family}}>
      <ToolSdk state={state} time={frame} />
      <StorySfx story={TOOLSDK_STORY} />
    </AbsoluteFill>
  );
};
