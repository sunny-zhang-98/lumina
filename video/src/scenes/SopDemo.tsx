// SOP：第三样东西 —— 一个文件说清流程、模式、策略。
//
//   ① 顶部一句标题 + sop.yaml 里三件事都在，每段高亮一张卡（20 帧）
//   ② 可以像分享 skills 一样分享
//
// 颜色全部取自 theme.ts。

import React from 'react';
import {AbsoluteFill, interpolate, useCurrentFrame} from 'remotion';
import {COLOR, EASE, FONT} from '../theme';
import {StorySfx} from '../components/StorySfx';
import {makeStory, type ActionDef} from '../timeline/timeline';

const CLAMP = {extrapolateLeft: 'clamp', extrapolateRight: 'clamp'} as const;
const ease = (t: number, a: number, b: number) =>
  interpolate(t, [a, b], [0, 1], {...CLAMP, easing: EASE.out});

const rgba = (hex: string, a: number) => {
  const n = parseInt(hex.slice(1), 16);
  return `rgba(${(n >> 16) & 255}, ${(n >> 8) & 255}, ${n & 255}, ${a})`;
};

type State = {step: number; since: number};
type Action = {type: 'go'; step: number};

const EMPTY: State = {step: 0, since: 0};
const reduce = (_s: State, a: Action, at = 0): State => ({step: a.step, since: at});

const S = {yaml: 0, share: 1} as const;

/** 画布尺寸（1920×1080），SVG 铺满用 */
const W = 1920;
const H = 1080;

/** 每张卡点亮 20 帧 */
const CARD_FRAMES = 20;

export const SOP_DEFS: Partial<Record<Action['type'], ActionDef<Action>>> = {
  go: {frames: 0, sfx: null},
};

export const SOP_STORY = makeStory<State, Action>(EMPTY, reduce, SOP_DEFS, [
  {id: 'yaml', frames: CARD_FRAMES * 3 + 60, type: 'go', step: S.yaml},
  {id: 'share', frames: 160, type: 'go', step: S.share},
]);

export const SOP_DEMO_FRAMES = SOP_STORY.frames;

// ---------------------------------------------------------------- 数据

/** band：这一行属于哪一段（0 流程 / 1 模式 / 2 策略 / -1 无） */
const YAML: {t: string; band: number}[] = [
  {t: 'name: rust-check', band: -1},
  {t: '', band: -1},
  {t: 'flow:                        # 流程', band: 0},
  {t: '  - switch_mode: 需求沟通', band: 0},
  {t: '  - user: 说出要改什么', band: 0},
  {t: '  - instruction: 先读代码再动手', band: 0},
  {t: '  - switch_mode: 自动开发', band: 0},
  {t: '', band: -1},
  {t: 'mode:                        # 模式定义', band: 1},
  {t: '  需求沟通: { tools: [fs_read_file, fs_grep] }', band: 1},
  {t: '  自动开发: { tools: [fs_edit_file, fs_run_command] }', band: 1},
  {t: '', band: -1},
  {t: 'policies:                    # 策略定义', band: 2},
  {t: '  - name: doc-line-limit', band: 2},
  {t: '    type: blacklist', band: 2},
  {t: '    tool: fs_edit_file', band: 2},
  {t: '    script: |', band: 2},
  {t: '      -- docs 下的 md，一次最多改 5 行', band: 2},
];

const CARDS = [
  {k: '流程', d: '一个节点接一个节点，先做什么、卡在哪一步都写死'},
  {k: '模式定义', d: '每个模式给一组工具，一套放行规则'},
  {k: '策略定义', d: '一段 Lua，判断这次调用过不过'},
];

const yamlRow = (t: string) => {
  const i = t.indexOf('#');
  if (i < 0) return <span>{t}</span>;
  return (
    <>
      <span>{t.slice(0, i)}</span>
      <span style={{color: COLOR.textFaint}}>{t.slice(i)}</span>
    </>
  );
};

// ---------------------------------------------------------------- ① 一个文件三样东西

const YamlStage: React.FC<{l: number}> = ({l}) => {
  const span = CARD_FRAMES;
  const start = 40;
  const band = l < start ? -1 : Math.min(2, Math.floor((l - start) / span));
  const inP = ease(l, 0, 16);
  const headIn = ease(l, 6, 26);

  return (
    <>
      {/* 顶部标题：这是 SOP，以及它在哪 */}
      <div
        style={{
          position: 'absolute',
          left: 0,
          right: 0,
          top: 40,
          textAlign: 'center',
          opacity: headIn,
        }}
      >
        <div style={{fontFamily: FONT.family, fontSize: 34, color: COLOR.text, letterSpacing: 2}}>
          SOP —— 流程、模式、策略，全在一个文件里
        </div>
        <div
          style={{
            marginTop: 10,
            fontFamily: FONT.mono,
            fontSize: 19,
            color: COLOR.textFaint,
          }}
        >
          ~/.lumina/sop/rust-check.sop.yaml
        </div>
      </div>

      <div
        style={{
          position: 'absolute',
          left: 90,
          top: 150,
          width: 1060,
          height: 760,
          borderRadius: 14,
          border: `1px solid ${COLOR.border}`,
          background: COLOR.bgSoft,
          overflow: 'hidden',
          opacity: inP,
        }}
      >
        <div
          style={{
            height: 44,
            display: 'flex',
            alignItems: 'center',
            gap: 14,
            padding: '0 20px',
            borderBottom: `1px solid ${COLOR.border}`,
            background: COLOR.surface2,
          }}
        >
          <span style={{fontFamily: FONT.mono, fontSize: 18, color: COLOR.textDim}}>
            rust-check.sop.yaml
          </span>
          <span style={{fontFamily: FONT.mono, fontSize: 15, color: COLOR.textFaint}}>
            ~/.lumina/sop/
          </span>
        </div>

        <div style={{padding: '10px 0'}}>
          {YAML.map((row, i) => {
            const on = row.band === band;
            return (
              <div
                key={i}
                style={{
                  display: 'flex',
                  alignItems: 'center',
                  height: 36,
                  background: on ? rgba(COLOR.accent, 0.12) : 'transparent',
                }}
              >
                <span
                  style={{
                    width: 46,
                    flexShrink: 0,
                    paddingRight: 14,
                    textAlign: 'right',
                    fontFamily: FONT.mono,
                    fontSize: 15,
                    color: on ? COLOR.accent : COLOR.textFaint,
                  }}
                >
                  {i + 1}
                </span>
                <span
                  style={{
                    fontFamily: FONT.mono,
                    fontSize: 19,
                    whiteSpace: 'pre',
                    color: on ? COLOR.text : COLOR.textDim,
                  }}
                >
                  {yamlRow(row.t)}
                </span>
              </div>
            );
          })}
        </div>
      </div>

      <div
        style={{
          position: 'absolute',
          left: 1210,
          top: 230,
          width: 620,
          display: 'flex',
          flexDirection: 'column',
          gap: 24,
          opacity: inP,
        }}
      >
        {CARDS.map((c, i) => {
          const on = band === i;
          return (
            <div
              key={c.k}
              style={{
                padding: '24px 28px',
                borderRadius: 12,
                border: `1px solid ${on ? COLOR.accent : COLOR.border}`,
                background: on ? rgba(COLOR.accent, 0.1) : COLOR.panel,
                opacity: on ? 1 : 0.45,
              }}
            >
              <div style={{fontSize: 28, color: COLOR.text}}>{c.k}</div>
              <div style={{marginTop: 10, fontSize: 20, lineHeight: 1.5, color: COLOR.textDim}}>
                {c.d}
              </div>
            </div>
          );
        })}
      </div>
    </>
  );
};

// 分享：左边卡片 (110,400) 660×180 → 右边卡片 (1150,400) 660×180
// 连线从左边卡片的右边缘中点，到右边卡片的左边缘中点
const CARD_W = 660;
const CARD_Y = 400;
const CARD_H = 180;
const SH_LEFT_X = 110;
const SH_RIGHT_X = 1150;
const SH_X1 = SH_LEFT_X + CARD_W; // 770
const SH_X2 = SH_RIGHT_X; // 1150
const SH_Y = CARD_Y + CARD_H / 2; // 490
/** 贝塞尔：两个控制点各在两端 dx 处，出/入都水平 */
const SH_DX = 190;
const SHARE_D =
  `M ${SH_X1} ${SH_Y} ` +
  `C ${SH_X1 + SH_DX} ${SH_Y}, ${SH_X2 - SH_DX} ${SH_Y}, ${SH_X2} ${SH_Y}`;

/** 三次贝塞尔在 t 处的点 —— 跟着「飞过去的文件」走 */
const bezXY = (t: number) => {
  const p1x = SH_X1 + SH_DX;
  const p2x = SH_X2 - SH_DX;
  const mt = 1 - t;
  const a = mt * mt * mt;
  const b = 3 * mt * mt * t;
  const c = 3 * mt * t * t;
  const d = t * t * t;
  return {
    x: a * SH_X1 + b * p1x + c * p2x + d * SH_X2,
    y: SH_Y,
  };
};

const ShareArrow: React.FC<{color: string; id: string; size?: number}> = ({
  color,
  id,
  size = 12,
}) => (
  <marker
    id={id}
    viewBox="0 0 12 12"
    refX={10}
    refY={6}
    markerWidth={size}
    markerHeight={size}
    orient="auto"
    markerUnits="userSpaceOnUse"
  >
    <path d="M 1 1 L 11 6 L 1 11" fill="none" stroke={color} strokeWidth={2} />
  </marker>
);

// ---------------------------------------------------------------- ② 分享

const ShareStage: React.FC<{l: number}> = ({l}) => {
  const aIn = ease(l, 4, 26);
  const p = ease(l, 30, 92);
  const bIn = ease(l, 88, 112);

  const card = (title: string, op: number): React.ReactNode => (
    <div
      style={{
        width: 660,
        height: 180,
        borderRadius: 14,
        border: `1px solid ${COLOR.border}`,
        background: COLOR.panel,
        padding: '24px 30px',
        opacity: op,
        transform: `translateY(${Math.round((1 - op) * 10)}px)`,
      }}
    >
      <div style={{fontSize: 20, color: COLOR.textFaint}}>{title}</div>
      <div style={{marginTop: 14, fontFamily: FONT.mono, fontSize: 23, color: COLOR.textDim}}>
        ~/.lumina/sop/
      </div>
      <div style={{marginTop: 8, fontFamily: FONT.mono, fontSize: 23, color: COLOR.accent}}>
        rust-check.sop.yaml
      </div>
    </div>
  );

  return (
    <>
      <div
        style={{
          position: 'absolute',
          left: 0,
          right: 0,
          top: 130,
          textAlign: 'center',
          fontSize: 30,
          color: COLOR.textFaint,
          opacity: aIn,
        }}
      >
        像分享 skills 一样
      </div>

      <div style={{position: 'absolute', left: SH_LEFT_X, top: CARD_Y}}>
        {card('我的电脑', aIn)}
      </div>

      <div style={{position: 'absolute', left: SH_RIGHT_X, top: CARD_Y}}>
        {card('同事的电脑', bIn)}
      </div>

      {/* 中间那道箭头：一条贝塞尔，走 pathLength 生长，箭头跟着线尖 */}
      <svg
        width={W}
        height={H}
        style={{position: 'absolute', inset: 0, pointerEvents: 'none'}}
      >
        <defs>
          <ShareArrow color={COLOR.accent} id="sop-share-arrow" />
        </defs>
        <path
          d={SHARE_D}
          fill="none"
          stroke={COLOR.accent}
          strokeWidth={2.5}
          pathLength={1}
          strokeDasharray={1}
          strokeDashoffset={1 - p}
          strokeLinecap="round"
          markerEnd={p > 0.02 ? 'url(#sop-share-arrow)' : undefined}
          opacity={aIn}
        />
      </svg>

      {/* 飞过去的那个文件：沿同一条贝塞尔的 t=p 处定位 */}
      <div
        style={{
          position: 'absolute',
          left: bezXY(p).x,
          top: bezXY(p).y - 18,
          padding: '6px 12px',
          borderRadius: 7,
          border: `1px solid ${COLOR.accent}`,
          background: COLOR.bg,
          fontFamily: FONT.mono,
          fontSize: 17,
          color: COLOR.text,
          opacity: aIn * (p > 0 && p < 1 ? 1 : 0),
          whiteSpace: 'nowrap',
        }}
      >
        sop
      </div>
    </>
  );
};

// ---------------------------------------------------------------- 组件

export const SopDemo: React.FC = () => {
  const frame = useCurrentFrame();
  const now = SOP_STORY.now(frame);
  const cur = now.step.id;
  // 这一步的相对帧（0 = 这一步起点）
  const l = now.d;

  const fadeIn = interpolate(frame, [0, 15], [0, 1], CLAMP);

  return (
    <AbsoluteFill style={{backgroundColor: COLOR.bg, opacity: fadeIn, overflow: 'hidden'}}>
      {cur === 'yaml' ? <YamlStage l={l} /> : null}
      {cur === 'share' ? <ShareStage l={l} /> : null}
      <StorySfx story={SOP_STORY} defs={SOP_DEFS} />
    </AbsoluteFill>
  );
};
