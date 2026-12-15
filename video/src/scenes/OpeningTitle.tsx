// 片头：Lumina —— 一个全新范式的 Agent。
//
//   ① 幕间字卡：Lumina 一个全新范式的 Agent
//   ② Logo + 三句简介逐行出来
//   ③ 落点：人控制一切
//
// 没有点击、无光标，state 只有一个 step。
// 颜色全部取自 theme.ts，动画只有 opacity + 整像素 translateY；
// 字号缩放走 zoom（LogoMark 自身那段 3D 是镜头语言，不在此列）。

import React from 'react';
import {AbsoluteFill, interpolate, useCurrentFrame} from 'remotion';
import {COLOR, EASE, FONT} from '../theme';
import {LogoMark} from '../components/LogoMark';
import {SceneCaption} from '../components/SceneCaption';
import {StorySfx} from '../components/StorySfx';
import {makeStory} from '../story';

const CLAMP = {extrapolateLeft: 'clamp', extrapolateRight: 'clamp'} as const;
const ease = (t: number, a: number, b: number) =>
  interpolate(t, [a, b], [0, 1], {...CLAMP, easing: EASE.out});

/** 整像素位移，避免中文亚像素重采样 */
const rise = (a: number, d = 10) => `translateY(${Math.round((1 - a) * d)}px)`;

type State = {step: number; since: number};
type Action = {type: 'go'; step: number};

const EMPTY: State = {step: 0, since: 0};
const reduce = (_s: State, a: Action, at = 0): State => ({step: a.step, since: at});

const S = {title: 0, intro: 1, claim: 2} as const;

// 字卡不是 interlude（有 interlude 会走 scene 音效），但元素要淡出：
// 所以用「这一步是不是字卡」来判断，而不是读 step.interlude。
const CARD_STEPS = new Set<number>([S.title]);

export const OPENING_TITLE_STORY = makeStory(EMPTY, reduce, [
  {
    dur: 120,
    action: {type: 'go', step: S.title},
    note: 'Lumina —— 一个全新范式的 Agent',
    hold: 0,
  },
  {
    dur: 420,
    action: {type: 'go', step: S.intro},
    note: '透明可控 · 人类决策 · SOP 编排 · 反 MCP 工具注册',
  },
  {
    dur: 210,
    action: {type: 'go', step: S.claim},
    note: '人控制一切',
  },
]);

export const OPENING_TITLE_FRAMES = OPENING_TITLE_STORY.frames;

// ---------------------------------------------------------------- ② 简介

const LINES = [
  {k: '透明', d: '每一步都看得见 —— 场景、工具、策略，全摆在你面前'},
  {k: '可控', d: '下一步做什么由你定，AI 只在当前场景里干活'},
  {k: '可编排', d: '流程写进 SOP 文件，不用改代码，还能像 skills 一样分享'},
];

const IntroStage: React.FC<{l: number; frame: number}> = ({l, frame}) => {
  const logoIn = ease(l, 0, 30);
  const titleIn = ease(l, 18, 48);

  return (
    <>
      <div
        style={{
          position: 'absolute',
          left: 190,
          top: 190,
          display: 'flex',
          alignItems: 'center',
          gap: 44,
        }}
      >
        <div style={{opacity: logoIn}}>
          <LogoMark size={300} t={frame} />
        </div>

        <div style={{opacity: titleIn, transform: rise(titleIn, 12)}}>
          <div
            style={{
              fontFamily: FONT.family,
              fontSize: 108,
              fontWeight: 700,
              letterSpacing: 8,
              lineHeight: 1.1,
              color: COLOR.text,
            }}
          >
            Lumina
          </div>
          <div
            style={{
              marginTop: 18,
              fontFamily: FONT.family,
              fontSize: 40,
              letterSpacing: 4,
              color: COLOR.textDim,
            }}
          >
            一个全新范式的 Agent
          </div>
        </div>
      </div>

      <div
        style={{
          position: 'absolute',
          left: 190,
          top: 566,
          width: 1540,
          display: 'flex',
          flexDirection: 'column',
          gap: 16,
        }}
      >
        {LINES.map((ln, i) => {
          const a = ease(l, 70 + i * 22, 96 + i * 22);
          return (
            <div
              key={ln.k}
              style={{
                display: 'flex',
                alignItems: 'baseline',
                gap: 26,
                opacity: a,
                transform: rise(a),
              }}
            >
              <span
                style={{
                  width: 146,
                  flexShrink: 0,
                  fontSize: 30,
                  fontWeight: 700,
                  color: COLOR.accent,
                }}
              >
                {ln.k}
              </span>
              <span style={{fontSize: 26, lineHeight: 1.6, color: COLOR.textDim}}>
                {ln.d}
              </span>
            </div>
          );
        })}
      </div>
    </>
  );
};

// ---------------------------------------------------------------- ③ 落点

const ClaimStage: React.FC<{l: number; frame: number}> = ({l, frame}) => {
  const a = ease(l, 0, 26);
  return (
    <div
      style={{
        position: 'absolute',
        inset: 0,
        display: 'flex',
        flexDirection: 'column',
        alignItems: 'center',
        justifyContent: 'center',
        gap: 40,
      }}
    >
      <div style={{opacity: a}}>
        <LogoMark size={220} t={frame} />
      </div>
      <div
        style={{
          fontFamily: FONT.family,
          fontSize: 92,
          fontWeight: 700,
          letterSpacing: 10,
          color: COLOR.text,
          opacity: a,
          transform: rise(a, 12),
        }}
      >
        人控制一切
      </div>
    </div>
  );
};

// ---------------------------------------------------------------- 组件

export const OpeningTitle: React.FC = () => {
  const frame = useCurrentFrame();
  const state = OPENING_TITLE_STORY.state(frame);
  const l = Math.max(0, frame - state.since);
  const fadeIn = interpolate(frame, [0, 15], [0, 1], CLAMP);

  const idx = OPENING_TITLE_STORY.index(frame);
  const curStep = OPENING_TITLE_STORY.steps[idx];
  const local = frame - (OPENING_TITLE_STORY.starts[idx] ?? 0);
  const CARD_FADE = 12;
  const act = curStep?.action as {step?: number} | undefined;
  const cardOp = act && CARD_STEPS.has(act.step ?? -1)
    ? Math.min(
        interpolate(local, [0, CARD_FADE], [0, 1], CLAMP),
        interpolate(local, [curStep.dur - CARD_FADE, curStep.dur], [1, 0], CLAMP),
      )
    : 0;

  return (
    <AbsoluteFill
      style={{backgroundColor: COLOR.bg, opacity: fadeIn, overflow: 'hidden'}}
    >
      <div style={{position: 'absolute', inset: 0, opacity: 1 - cardOp}}>
        {state.step === S.intro ? <IntroStage l={l} frame={frame} /> : null}
        {state.step === S.claim ? <ClaimStage l={l} frame={frame} /> : null}
      </div>

      {/* 开头字卡 */}
      <div
        style={{
          position: 'absolute',
          inset: 0,
          display: 'flex',
          alignItems: 'center',
          justifyContent: 'center',
          opacity: cardOp,
          pointerEvents: 'none',
        }}
      >
        <div
          style={{
            fontFamily: FONT.family,
            fontSize: 72,
            lineHeight: 1.3,
            letterSpacing: 4,
            color: COLOR.text,
            textAlign: 'center',
            transform: rise(cardOp),
          }}
        >
          {curStep?.note}
        </div>
      </div>

      <SceneCaption story={OPENING_TITLE_STORY} frame={frame} fade={1 - cardOp} />
      <StorySfx story={OPENING_TITLE_STORY} />
    </AbsoluteFill>
  );
};
