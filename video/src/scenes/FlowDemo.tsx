import React from 'react';
import {AbsoluteFill, interpolate, useCurrentFrame} from 'remotion';
import {COLOR, EASE, FONT} from '../theme';
import {FLOW_CARD, FlowView, measureFlow, type FlowState} from '../components/FlowView';
import {StorySfx} from '../components/StorySfx';
import {reduce, type FlowAction} from '../components/flowActions';
import {makeStory, type Step} from '../story';

// 演示：一张流视图。起点永远是一个用户节点，从它往下演示分支：
//   分支一 —— 后面挂 N 个指令节点（口语化表达 / 重新思考 / 总结 / 调查）
//   分支四 —— 总结 + 清理节点（删除窗口拉近到 20 轮会话前）
// 一条走完收起来，回到用户节点再演示下一条。
// 画面 = f(story, time)：节点坐标、边的连接、走哪条全写在 step 里。

type FlowStep = Step<FlowAction>;

const MA = 100; // 主列 x

/** 摆节点、连线：纯铺陈，不加停顿（hold: 0），一串放完才停 */
const place = (dur: number, action: FlowAction): FlowStep => ({
  dur,
  action,
  hold: 0,
});

/**
 * 流视图的时刻表。也导出去给 OpeningDemo 用 —— 那边把这一段接在第⑤段之后，
 * 消息视图和流视图同屏交叉淡切，不能各算一套。
 */
export const FLOW_STORY = makeStory<FlowState, FlowAction>(
  {nodes: [], edges: []},
  reduce,
  [
    // ── 起点：一个用户节点。默认就停在这儿，你想说多少轮都行
    place(
      26,
      {type: 'add', node: {id: 'u1', kind: 'user', label: '对话', sub: '默认停在这里，可以无限轮', x: MA, y: 0}},
    ),

    // ── 分支一：这个节点后面能挂 N 个指令节点 —— 常用操作，定义一次
    place(16, {type: 'add', node: {id: 'i1', kind: 'instruction', label: '口语化表达', x: MA, y: 116}}),
    place(16, {type: 'add', node: {id: 'i2', kind: 'instruction', label: '重新思考', x: MA, y: 232}}),
    place(16, {type: 'add', node: {id: 'i3', kind: 'instruction', label: '总结', x: MA, y: 348}}),
    place(16, {type: 'add', node: {id: 'i4', kind: 'instruction', label: '调查', x: MA, y: 464}}),

    place(8, {type: 'edge', id: 'e1', from: 'u1', to: 'i1'}),
    place(8, {type: 'edge', id: 'e2', from: 'i1', to: 'i2'}),
    place(8, {type: 'edge', id: 'e3', from: 'i2', to: 'i3'}),
    place(8, {type: 'edge', id: 'e4', from: 'i3', to: 'i4'}),

    // ── 沿边走：一个节点一件事，串起来就是连续操作
    {dur: 28, action: {type: 'walk', to: 'i1'}},
    {dur: 28, action: {type: 'walk', to: 'i2'}},
    {dur: 28, action: {type: 'walk', to: 'i3'}},
    {dur: 28, action: {type: 'walk', to: 'i4'}},

    // 走完回到用户节点：接着说什么都行
    place(8, {type: 'edge', id: 'e5', from: 'i4', to: 'u1'}),
    {dur: 28, action: {type: 'walk', to: 'u1'}},

    // 这条分支收起来，换下一条
    {dur: 34, action: {type: 'drop', ids: ['i1', 'i2', 'i3', 'i4']}},

    // ── 分支四：总结 + 清理节点 —— 把删除窗口拉近到 20 轮会话前
    place(16, {type: 'add', node: {id: 's1', kind: 'instruction', label: '总结', sub: '把这轮干的活收个尾', x: MA, y: 116}}),
    place(16, {type: 'add', node: {id: 'c1', kind: 'cleanup', label: '清理消息', sub: '删除窗口拉近到 20 轮会话前', x: MA, y: 232}}),

    place(8, {type: 'edge', id: 'e6', from: 'u1', to: 's1'}),
    place(8, {type: 'edge', id: 'e7', from: 's1', to: 'c1'}),

    {dur: 28, action: {type: 'walk', to: 's1'}},
    {dur: 32, action: {type: 'walk', to: 'c1'}},
  ],
);

export const FLOW_DEMO_FRAMES = FLOW_STORY.frames;

/** 内容区高度：标题 + 字幕固定，剩下给视口 */
const VIEW_H = 700;

const clamp01 = (v: number) => Math.min(1, Math.max(0, v));
const lift = (v: number) =>
  interpolate(clamp01(v), [0, 1], [0, 1], {easing: EASE.out});

const clamp = {extrapolateLeft: 'clamp', extrapolateRight: 'clamp'} as const;

/**
 * 画面本体。时间从外面给 —— 接在别的镜头后面时，局部帧 = 全局帧 - 起点。
 * 不带底色：要能垫在消息视图上面做交叉淡切，背景由外层画。
 */
export const FlowStage: React.FC<{time: number}> = ({time}) => {
  const frame = time;
  const state = FLOW_STORY.state(frame);
  const titleIn = interpolate(frame, [0, 20], [0, 1], {...clamp, easing: EASE.out});

  // 图比视口高：按「最下面那个节点的入场进度」算高度，上移是连续的
  const {width} = measureFlow(state);
  const grown = state.nodes.reduce(
    (m, n) => Math.max(m, (n.y + FLOW_CARD.h) * lift((frame - n.bornFrame) / 16)),
    0,
  );
  const offset = Math.round(Math.min(0, VIEW_H - grown));

  return (
    <AbsoluteFill
      style={{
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
        <div style={{fontSize: 34, fontWeight: 700, letterSpacing: 1}}>流视图</div>
        <div style={{fontSize: 20, color: COLOR.textFaint, fontFamily: FONT.mono}}>
          FlowView · 图 · 动作驱动
        </div>
      </div>

      <div
        style={{
          position: 'relative',
          height: VIEW_H,
          overflow: 'hidden',
        }}
      >
        <div
          style={{
            position: 'absolute',
            left: '50%',
            top: 20,
            transform: `translate(-50%, ${offset}px)`,
            width,
          }}
        >
          <FlowView state={state} time={frame} />
        </div>

        {/* 上下渐隐：滚出视口的节点有交代 */}
        <div
          style={{
            position: 'absolute',
            left: 0,
            right: 0,
            top: 0,
            height: 70,
            background: `linear-gradient(${COLOR.bg}, transparent)`,
            pointerEvents: 'none',
          }}
        />
        <div
          style={{
            position: 'absolute',
            left: 0,
            right: 0,
            bottom: 0,
            height: 90,
            background: `linear-gradient(transparent, ${COLOR.bg})`,
            pointerEvents: 'none',
          }}
        />
      </div>

      <StorySfx story={FLOW_STORY} />
    </AbsoluteFill>
  );
};

/** 单独成镜时用：自己取帧、自己铺底 */
export const FlowDemo: React.FC = () => {
  const frame = useCurrentFrame();
  return (
    <AbsoluteFill style={{backgroundColor: COLOR.bg}}>
      <FlowStage time={frame} />
    </AbsoluteFill>
  );
};
