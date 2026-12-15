// 第 3 镜：渲染视图里怎么标。
//
// 对应 DESIGN.md：
//   「Lumina 提供了新的方式」
//   「在 Lumina 上光标移入一个助手消息，出现简写和删除按钮」
//   「点简写：这条消息被简写，工具变成了简略信息」
//   「点另一个删除按钮：这个消息被删除（默认用渲染模式）」
//   「视角放到全局，看到有很多过程消息」
//   「鼠标移动到用户消息，直接点简写，整轮变一个简写块」
//   「鼠标移动到另个用户消息，点删除，整轮消失」
//
// 一镜到底。唯一的镜头运动是「拉远 → 看清全局 → 拉回」，最后再拉远收尾。
// 这一处用 scale 缩小：它是镜头语言（让观众看清整体），不是放大内容的手段。
// 缩到 0.7 以下时正文整体不画（hideBody），只留气泡 / 工具卡的轮廓 ——
// 文字被缩小时重采样必然发虚，与其糊着不如只给形状。
//
// 时间轴分两段：
//   A. 0 → SETTLE_END：老实铺完 12 轮消息（这中间不做任何动作）
//   B. SETTLE_END → 尾：四次点击 + 两次拉远
// 点击必须在消息铺完之后 —— 目标不在 DOM 里，ClickCursor 取不到坐标，
// 光标会僵在画面外，按钮也 hover 不出来。

import React from 'react';
import {AbsoluteFill, Easing, interpolate, useCurrentFrame} from 'remotion';
import {ContextCompare} from '../components/ContextCompare';
import {ClickCursor, useClickCursor, type ClickStep} from '../components/ClickCursor';
import {reduce} from '../components/contextActions';
import type {Action} from '../components/contextActions';
import {CLICK_SETTLE} from '../timing';
import {MARK_STORY, MARK_TARGETS} from './markMessages';
import {COLOR, FONT} from '../theme';

// ---------------------------------------------------------------- 段落边界

const P = {
  /** 大字「Lumina 提供了新的方式」 */
  sloganIn: 40,
  sloganHold: 110,
  sloganOut: 150,
  /** 主画面推入 */
  sceneIn: 180,
  /** 12 轮消息铺完的时刻（MARK_STORY 是把 render(true) 也算进去的） */
  settled: MARK_STORY.frames,
  /** 铺完后再停这么久，让人先把这一屏看完 */
  readHold: 90,
} as const;

/** 第一次点击的生效帧：消息全在之后 */
const T1 = P.settled + P.readHold + CLICK_SETTLE;
const T2 = T1 + 460;
const T3 = T2 + 1100;
const T4 = T3 + 460;

/** 第一次拉远：T2 之后（单条两条都标完了），看全局 */
const Z1_OUT = T2 + 180;
const Z1_IN = Z1_OUT + 440;
/** 结尾再拉远一次 */
const Z2_OUT = T4 + 260;

const END = Z2_OUT + 460;

export const MARK_DEMO_FRAMES = END;

// ---------------------------------------------------------------- 动作流

const FLOW: {at: number; action: Action; target: string}[] = [
  // P2 单条简写：a2-0 这条助手回复压成一行
  {at: T1, action: {type: 'markMsg', id: 'a2-0', mark: 'summarize'}, target: MARK_TARGETS.oneSummarize},
  // P3 单条删除：a5-0
  {at: T2, action: {type: 'markMsg', id: 'a5-0', mark: 'exclude'}, target: MARK_TARGETS.oneExclude},
  // P5 整轮简写：第 6 轮
  {at: T3, action: {type: 'markTurn', turnId: 't6', mark: 'summarize'}, target: MARK_TARGETS.turnSummarize},
  // P6 整轮删除：第 9 轮
  {at: T4, action: {type: 'markTurn', turnId: 't9', mark: 'exclude'}, target: MARK_TARGETS.turnExclude},
];

/**
 * 光标脚本：`from` 比生效帧早 CLICK_SETTLE。
 * ClickCursor 内部 pressAt=44、press 结束在 54，正好等于 CLICK_SETTLE，
 * 所以 duration 也用 CLICK_SETTLE，按下那一刻就是 action 生效那一刻。
 */
const CURSOR_STEPS: ClickStep[] = [
  {from: T1 - CLICK_SETTLE, duration: CLICK_SETTLE, target: MARK_TARGETS.oneSummarize},
  {from: T2 - CLICK_SETTLE, duration: CLICK_SETTLE, target: MARK_TARGETS.oneExclude},
  {from: T3 - CLICK_SETTLE, duration: CLICK_SETTLE, target: MARK_TARGETS.turnSummarize},
  {from: T4 - CLICK_SETTLE, duration: CLICK_SETTLE, target: MARK_TARGETS.turnExclude},
];

/** 光标起点：画布右下角外侧，从画面外滑进来 */
const REST = {x: 1880, y: 1060};

// ---------------------------------------------------------------- 主组件

export const MarkDemo: React.FC = () => {
  const frame = useCurrentFrame();

  // 消息内容铺在 settled 之前；铺完之后时间冻结，画面停在最后一条
  const storyTime = Math.min(frame, MARK_STORY.frames);
  const baseState = MARK_STORY.state(storyTime);

  // 叠加本镜的标记动作
  const state = FLOW.reduce(
    (s, e) => (e.at <= frame ? reduce(s, e.action, e.at) : s),
    baseState,
  );

  const cursor = useClickCursor(CURSOR_STEPS, REST);

  // ── 缩放：两次拉远
  const zoom1 = interpolate(
    frame,
    [Z1_OUT, Z1_OUT + 90, Z1_IN - 60, Z1_IN],
    [1, 0.62, 0.62, 1],
    {easing: Easing.inOut(Easing.cubic), extrapolateLeft: 'clamp', extrapolateRight: 'clamp'},
  );
  const zoom2 = interpolate(frame, [Z2_OUT, Z2_OUT + 90], [1, 0.62], {
    easing: Easing.inOut(Easing.cubic),
    extrapolateLeft: 'clamp',
    extrapolateRight: 'clamp',
  });
  const zoom = Math.min(zoom1, zoom2);

  // 0.7 以下不画正文：缩小时文字一定发虚，不如只留形状
  const hideBody = zoom < 0.7;

  // ── 开场大字
  const sloganAlpha =
    frame < P.sceneIn
      ? interpolate(
          frame,
          [P.sloganIn, P.sloganIn + 40, P.sloganHold, P.sloganOut],
          [0, 1, 1, 0],
          {extrapolateLeft: 'clamp', extrapolateRight: 'clamp'},
        )
      : 0;
  const lineW = interpolate(frame, [P.sloganHold, P.sloganHold + 50], [0, 720], {
    easing: Easing.out(Easing.cubic),
    extrapolateLeft: 'clamp',
    extrapolateRight: 'clamp',
  });

  // ── 主画面推入
  const sceneAlpha = interpolate(frame, [P.sceneIn, P.sceneIn + 30], [0, 1], {
    extrapolateLeft: 'clamp',
    extrapolateRight: 'clamp',
  });
  const sceneY = Math.round(
    interpolate(frame, [P.sceneIn, P.sceneIn + 34], [24, 0], {
      easing: Easing.out(Easing.cubic),
      extrapolateLeft: 'clamp',
      extrapolateRight: 'clamp',
    }),
  );

  // 拉远时右下角的说明
  const hint1 = interpolate(
    frame,
    [Z1_OUT + 150, Z1_OUT + 200, Z1_IN - 120, Z1_IN - 70],
    [0, 1, 1, 0],
    {extrapolateLeft: 'clamp', extrapolateRight: 'clamp'},
  );
  const hint2 = interpolate(frame, [Z2_OUT + 120, Z2_OUT + 170], [0, 1], {
    extrapolateLeft: 'clamp',
    extrapolateRight: 'clamp',
  });

  return (
    <AbsoluteFill
      style={{backgroundColor: COLOR.bg, fontFamily: FONT.family, color: COLOR.text}}
    >
      {/* 开场：一句话接住第 2 镜的悬念 */}
      {sloganAlpha > 0.01 ? (
        <AbsoluteFill
          style={{
            alignItems: 'center',
            justifyContent: 'center',
            opacity: sloganAlpha,
            flexDirection: 'column',
            gap: 40,
          }}
        >
          <div style={{fontSize: 96, fontWeight: 700, letterSpacing: 6}}>
            Lumina 提供了新的方式
          </div>
          <div style={{width: lineW, height: 3, background: COLOR.accent, borderRadius: 2}} />
        </AbsoluteFill>
      ) : null}

      {/* 主画面：整段对话，可按 zoom 缩小 */}
      {sceneAlpha > 0.01 ? (
        <AbsoluteFill
          style={{
            opacity: sceneAlpha,
            transform: `translateY(${sceneY}px) scale(${zoom.toFixed(4)})`,
            transformOrigin: 'center center',
          }}
        >
          <ContextCompare
            state={state}
            time={storyTime}
            cursor={cursor}
            width={1600}
            hideBody={hideBody}
          />
        </AbsoluteFill>
      ) : null}

      {/* 光标：和画面一起缩放，不然会脱开 */}
      {sceneAlpha > 0.01 ? (
        <AbsoluteFill
          style={{
            opacity: sceneAlpha,
            pointerEvents: 'none',
            transform: `scale(${zoom.toFixed(4)})`,
            transformOrigin: 'center center',
          }}
        >
          <ClickCursor state={cursor} />
        </AbsoluteFill>
      ) : null}

      {/* 拉远时右下角的说明 */}
      {hint1 > 0.01 ? (
        <div
          style={{
            position: 'absolute',
            right: 90,
            bottom: 110,
            fontSize: 38,
            color: COLOR.textDim,
            opacity: hint1,
          }}
        >
          真正进上下文的没几条，剩下全是过程
        </div>
      ) : null}
      {hint2 > 0.01 ? (
        <div
          style={{
            position: 'absolute',
            right: 90,
            bottom: 110,
            fontSize: 38,
            color: COLOR.textDim,
            opacity: hint2,
          }}
        >
          标记留在原地，随时可以撤回
        </div>
      ) : null}
    </AbsoluteFill>
  );
};
