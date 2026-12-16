// 片头：Lumina —— 一个全新范式的 Agent。
//
//   ① 宝石居中浮现
//   ② 名字块出现，和宝石并排居中
//   ③ 居中停留一会儿，直接接正片（原来往左上移动 + 三行简介都删了）
//
// 没有点击、无光标。
// 颜色全部取自 theme.ts，动画只有 opacity + 整像素位移。

import React from 'react';
import {AbsoluteFill, interpolate, useCurrentFrame} from 'remotion';
import {COLOR, EASE, FONT, HEIGHT, WIDTH} from '../theme';
import {LogoMark} from '../components/LogoMark';
import {StorySfx} from '../components/StorySfx';
import {makeStory, type ActionDef} from '../timeline/timeline';

const CLAMP = {extrapolateLeft: 'clamp', extrapolateRight: 'clamp'} as const;
const ease = (t: number, a: number, b: number) =>
  interpolate(t, [a, b], [0, 1], {...CLAMP, easing: EASE.out});

/** 整像素位移，避免中文亚像素重采样 */
const rise = (a: number, d = 10) => `translateY(${Math.round((1 - a) * d)}px)`;

type State = {step: number; since: number};
type Action = {type: 'go'; step: number};

const EMPTY: State = {step: 0, since: 0};
const reduce = (_s: State, a: Action, at = 0): State => ({step: a.step, since: at});

const S = {logo: 0, name: 1, hold: 2} as const;

// ---- 布局常量
const LOGO = 300;
/** 名字块与 Logo 之间的间距 */
const GAP = 44;
/** 名字块按最长一行估的宽度、以及它的高度（Lumina 108 + margin 18 + 40） */
const NAME_W = 720;
const NAME_H = 108 * 1.1 + 18 + 40 * 1.4;
const GROUP_W = LOGO + GAP + NAME_W;
/** ① 宝石单独居中时它的左上角 */
const SOLO_X = (WIDTH - LOGO) / 2;
/** ② 整组（宝石+间距+名字块）居中时，宝石的左上角 */
const GROUP_X = (WIDTH - GROUP_W) / 2;
/** 垂直都按 Logo（高）居中，名字块对着它的中心 */
const CENTER_Y = (HEIGHT - LOGO) / 2;

export const OPENING_TITLE_DEFS: Partial<Record<Action['type'], ActionDef<Action>>> = {
  go: {frames: 0, sfx: null},
};

export const OPENING_TITLE_STORY = makeStory<State, Action>(EMPTY, reduce, OPENING_TITLE_DEFS, [
  // ① 宝石居中
  {id: 'logo', frames: 5, type: 'go', step: S.logo},
  // ② 名字块出现，和宝石并排居中
  {id: 'name', frames: 40, type: 'go', step: S.name},
]);

export const OPENING_TITLE_FRAMES = OPENING_TITLE_STORY.frames;

// ---------------------------------------------------------------- 组件

export const OpeningTitle: React.FC = () => {
  const frame = useCurrentFrame();
  const fadeIn = interpolate(frame, [0, 15], [0, 1], CLAMP);

  const at = (id: string) => OPENING_TITLE_STORY.at(id);

  // ① 宝石单独居中；② 起宝石往左让出名字块的位置（整组居中）
  // 用 groupIn 当进度：名字块淡入的同时宝石让位，一起结束
  const nameStep = at('name');
  const groupIn =
    frame >= nameStep.to
      ? 1
      : frame < nameStep.from
        ? 0
        : ease(frame - nameStep.from, 10, 40);
  const logoX = SOLO_X + (GROUP_X - SOLO_X) * groupIn;
  const logoY = CENTER_Y;

  // 名字块紧挨 Logo 右边
  // 垂直方向：名字块的块垂直中心对齐宝石中心，不是顶边对齐
  const nameX = logoX + LOGO + GAP;
  const nameY = logoY + LOGO / 2 - NAME_H / 2;

  // 名字块淡入：和「宝石让位」同一个进度
  const nameIn = groupIn;

  return (
    <AbsoluteFill
      style={{backgroundColor: COLOR.bg, opacity: fadeIn, overflow: 'hidden'}}
    >
      {/* 宝石：始终在 */}
      <div style={{position: 'absolute', left: logoX, top: logoY}}>
        <LogoMark size={LOGO} t={frame} />
      </div>

      {/* 名字块：② 起出现，之后常驻 */}
      {frame >= nameStep.from ? (
        <div
          style={{
            position: 'absolute',
            left: nameX,
            top: nameY,
            opacity: nameIn,
            transform: rise(nameIn, 12),
          }}
        >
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
      ) : null}

      <StorySfx story={OPENING_TITLE_STORY} defs={OPENING_TITLE_DEFS} />
    </AbsoluteFill>
  );
};
