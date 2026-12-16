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
import {TOOLSPEC_FRAMES, ToolSpec} from '../components/ToolSpec';
import {ToolSdk} from '../components/ToolSdk';
import {StorySfx} from '../components/StorySfx';
import {COLOR, FONT} from '../theme';
import {makeStory, pause} from '../timeline/timeline';

export const TOOLSDK_STORY = makeStory(null, (s) => s, {}, [
  pause(150, {id: 'npm'}),
  pause(TOOLSPEC_FRAMES, {id: 'define'}),
  pause(110, {id: 'world'}),
  pause(180, {id: 'connect'}),
  pause(200, {id: 'tabs'}),
  pause(150, {id: 'mode'}),
  pause(230, {id: 'mcp'}),
  pause(620, {id: 'run'}),
  pause(520, {id: 'peek'}),
  pause(560, {id: 'cases'}),
  pause(170, {id: 'outro'}),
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
