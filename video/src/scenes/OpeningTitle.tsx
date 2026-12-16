// 片头：Lumina —— 一个全新范式的 Agent。
//
//   ① 宝石居中浮现
//   ② 名字块出现，和宝石并排居中
//   ③ 名字+宝石整块往左上移动（缩小）
//   ④ 三行简介显示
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

const S = {logo: 0, name: 1, move: 2, lines: 3} as const;

// ---- 布局常量
const LOGO = 300;
/** 名字块与 Logo 之间的间距 */
const GAP = 44;
/** 左上角落位：Logo 缩到 200 */
const SMALL = 200;
const CORNER_X = 190;
const CORNER_Y = 110;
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

/** ③ 移到左上角用多少帧 */
const MOVE = 30;

// ---- 三行简介的出场节奏
/** 相邻两行开始的间隔（帧） */
const LINE_STEP = 12;
/** 单行淡入时长（帧） */
const LINE_FADE = 26;
/** 三行全部出完之后再停多久 */
const LINES_HOLD = 60;

// ---------------------------------------------------------------- 三行简介

const LINES = [
  {k: '透明', d: '每一步都看得见 —— 场景、工具、策略，全摆在你面前'},
  {k: '可控', d: '精细化权限控制，在限定范围内给AI最大的自由'},
  {k: '可编排', d: '流程写进 SOP 文件，不用改代码，还能像 skills 一样分享'},
];

/** 最后一行淡入完成的那一帧 + 停留 */
const LINES_DUR =
  (LINES.length - 1) * LINE_STEP + LINE_FADE + LINES_HOLD;

export const OPENING_TITLE_DEFS: Partial<Record<Action['type'], ActionDef<Action>>> = {
  go: {frames: 0, sfx: null},
};

export const OPENING_TITLE_STORY = makeStory<State, Action>(EMPTY, reduce, OPENING_TITLE_DEFS, [
  // ① 宝石居中
  {id: 'logo', frames: 5, type: 'go', step: S.logo},
  // ② 名字块出现，和宝石并排居中
  {id: 'name', frames: 60, type: 'go', step: S.name},
  // ③ 整块往左上移动
  {id: 'move', frames: MOVE, type: 'go', step: S.move},
  // ④ 三行简介：时长 = 最后一行淡入完 + 停留（LINES_DUR 已含停留）
  {id: 'lines', frames: LINES_DUR, type: 'go', step: S.lines},
]);

export const OPENING_TITLE_FRAMES = OPENING_TITLE_STORY.frames;

// ---------------------------------------------------------------- 组件

export const OpeningTitle: React.FC = () => {
  const frame = useCurrentFrame();
  const fadeIn = interpolate(frame, [0, 15], [0, 1], CLAMP);

  const at = (id: string) => OPENING_TITLE_STORY.at(id);

  // 整块从居中 → 左上角的进度，走完之后停在 1
  const moveStep = at('move');
  const moved =
    frame >= moveStep.to ? 1 : OPENING_TITLE_STORY.progressOf(frame, 'move');

  const size = LOGO + (SMALL - LOGO) * moved;
  // ① 宝石单独居中；② 起宝石要往左让出名字块的位置（整组居中）
  // 用 groupIn 当进度：名字块淡入的同时宝石让位，一起结束
  const nameStep = at('name');
  const groupIn =
    frame >= nameStep.to
      ? 1
      : frame < nameStep.from
        ? 0
        : ease(frame - nameStep.from, 10, 40);
  const baseX = SOLO_X + (GROUP_X - SOLO_X) * groupIn;
  const logoX = baseX + (CORNER_X - baseX) * moved;
  const logoY = CENTER_Y + (CORNER_Y - CENTER_Y) * moved;

  // 名字块紧挨 Logo 右边，整块移动时跟着走
  // 垂直方向：名字块的块垂直中心对齐宝石中心，不是顶边对齐
  const nameX = logoX + size + GAP;
  const nameY = logoY + size / 2 - NAME_H / 2;

  // 名字块淡入：和「宝石让位」同一个进度
  const nameIn = groupIn;

  return (
    <AbsoluteFill
      style={{backgroundColor: COLOR.bg, opacity: fadeIn, overflow: 'hidden'}}
    >
      {/* 宝石：始终在 */}
      <div style={{position: 'absolute', left: logoX, top: logoY}}>
        <LogoMark size={size} t={frame} />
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

      {/* 三行简介：④ 才出现 */}
      {frame >= at('lines').from ? (
        <div
          style={{
            position: 'absolute',
            left: CORNER_X + 100,
            top: CORNER_Y + SMALL + 60,
            width: 1540,
            display: 'flex',
            flexDirection: 'column',
            gap: 16,
          }}
        >
          {LINES.map((ln, i) => {
            // 行间间隔 / 单行淡入，两个乘数用同一个 STEP，否则区间会倒过来
            const a = ease(frame - at('lines').from, i * LINE_STEP, LINE_FADE + i * LINE_STEP);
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
      ) : null}

      <StorySfx story={OPENING_TITLE_STORY} defs={OPENING_TITLE_DEFS} />
    </AbsoluteFill>
  );
};
