import React from 'react';
import {AbsoluteFill, interpolate, useCurrentFrame} from 'remotion';
import {COLOR, EASE, FONT} from '../theme';
import {FrontendBridge} from '../components/FrontendBridge';
import {StorySfx} from '../components/StorySfx';
import {appOf, EMPTY_BRIDGE, reduce} from '../components/bridgeActions';
import {makeCamera} from '../components/camera';
import {makeStory} from '../story';

// 演示：给业务系统接入 AI。
// 前半把机制讲透（OA 请假），后半快切 ERP / CRM —— 换的只是这一份声明。

const argsOf = (key: string) => appOf(key).fields.map((f) => f.value);

export const BRIDGE_STORY = makeStory(EMPTY_BRIDGE, reduce, [
  {dur: 60},
  {dur: 44, action: {type: 'bind'}},
  {dur: 50},
  {dur: 40, action: {type: 'call', args: argsOf('oa')}},
  {dur: 80},
  {dur: 44, action: {type: 'ask'}},
  {dur: 60},
  {dur: 36, action: {type: 'confirm'}},
  {dur: 60},

  {dur: 56, action: {type: 'switch', app: 'erp'}},
  {dur: 40, action: {type: 'call', args: argsOf('erp')}},
  {dur: 40, action: {type: 'ask'}},
  {dur: 40, action: {type: 'confirm'}},

  {dur: 56, action: {type: 'switch', app: 'crm'}},
  {dur: 40, action: {type: 'call', args: argsOf('crm')}},
  {dur: 40, action: {type: 'ask'}},
  {dur: 40, action: {type: 'confirm'}},

  {dur: 80},
]);

export const BRIDGE_DEMO_FRAMES = BRIDGE_STORY.frames;

// 镜头：全景看三块窗口和工具卡的关系，推近看一块窗口里的细节。
// 推近时工具卡被推出画面是故意的 —— 这时候讲的是「值怎么落进表单」。
export const BRIDGE_CAM = makeCamera(
  [
    {at: 0, cx: 1360, cy: 600, s: 0.5},
    {at: 84, cx: 380, cy: 310, s: 0.95},
    {at: 410, cx: 380, cy: 310, s: 0.95},
    {at: 468, cx: 1360, cy: 600, s: 0.5},
    {at: 530, cx: 1360, cy: 310, s: 1},
    {at: 630, cx: 1360, cy: 310, s: 1},
    {at: 690, cx: 1360, cy: 600, s: 0.5},
    {at: 750, cx: 2340, cy: 310, s: 0.95},
    {at: 860, cx: 2340, cy: 310, s: 0.95},
    {at: 906, cx: 1360, cy: 600, s: 0.52},
  ],
  1780,
  660,
);

const clamp = {extrapolateLeft: 'clamp', extrapolateRight: 'clamp'} as const;

export const BridgeDemo: React.FC = () => {
  const frame = useCurrentFrame();
  const state = BRIDGE_STORY.state(frame);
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
          给业务系统接入 AI
        </div>
        <div style={{fontSize: 20, color: COLOR.textFaint, fontFamily: FONT.mono}}>
          一份声明 · 两个入口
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
        <FrontendBridge state={state} time={frame} camera={BRIDGE_CAM} />
      </div>

      <StorySfx story={BRIDGE_STORY} />
    </AbsoluteFill>
  );
};
