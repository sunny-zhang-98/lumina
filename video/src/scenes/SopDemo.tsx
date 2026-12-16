// SOP：skills 去哪了，我定义了一个新的旧词 —— SOP。
//
//   ① 两句话幕间
//   ② flows / modes / policies 三样东西，合成一个文件
//   ③ 一个 sop.yaml 里，三件事都在一起
//   ④ 它在你自己的目录下，可以像分享 skills 一样分享
//
// 颜色全部取自 theme.ts。

import React from 'react';
import {AbsoluteFill, interpolate, useCurrentFrame} from 'remotion';
import {COLOR, EASE, FONT} from '../theme';
import {StorySfx} from '../components/StorySfx';
import {card, makeStory, type ActionDef} from '../timeline/timeline';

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

const S = {card1: 0, card2: 1, merge: 2, yaml: 3, share: 4} as const;

export const SOP_DEFS: Partial<Record<Action['type'], ActionDef<Action>>> = {
  go: {frames: 0, sfx: null},
};

export const SOP_STORY = makeStory<State, Action>(EMPTY, reduce, SOP_DEFS, [
  card('skills 去哪了？', 96, {id: 'card1'}),
  card('我定义了一个新的旧词 —— SOP', 96, {id: 'card2', big: true}),
  {id: 'merge', frames: 240, type: 'go', step: S.merge},
  {id: 'yaml', frames: 300, type: 'go', step: S.yaml},
  {id: 'share', frames: 240, type: 'go', step: S.share},
]);

export const SOP_DEMO_FRAMES = SOP_STORY.frames;

// ---------------------------------------------------------------- 数据

const ROWS = [
  {dir: 'flows/', zh: '流程', c: COLOR.accentGreen},
  {dir: 'modes/', zh: '模式定义', c: COLOR.accentPurple},
  {dir: 'policies/', zh: '策略定义', c: COLOR.accentWarm},
];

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

// ---------------------------------------------------------------- ② 三样合一个

const MergeStage: React.FC<{l: number}> = ({l}) => {
  const out = ease(l, 150, 190);
  const resIn = ease(l, 190, 220);

  return (
    <>
      <div
        style={{
          position: 'absolute',
          left: 0,
          right: 0,
          top: 108,
          textAlign: 'center',
          fontFamily: FONT.mono,
          fontSize: 28,
          color: COLOR.textFaint,
          opacity: 1 - out,
        }}
      >
        ~/.lumina/
      </div>

      <div
        style={{
          position: 'absolute',
          left: 380,
          top: 196,
          width: 1160,
          display: 'flex',
          flexDirection: 'column',
          gap: 22,
          opacity: 1 - out,
          transform: `scale(${1 - 0.04 * out})`,
        }}
      >
        {ROWS.map((r, i) => {
          const a = ease(l, 6 + i * 8, 26 + i * 8);
          return (
            <div
              key={r.dir}
              style={{
                height: 100,
                display: 'flex',
                alignItems: 'center',
                gap: 20,
                padding: '0 30px',
                borderRadius: 12,
                border: `1px solid ${COLOR.border}`,
                background: COLOR.panel,
                opacity: a,
                transform: `translateX(${Math.round((1 - a) * -16)}px)`,
              }}
            >
              <span style={{width: 14, height: 14, borderRadius: 3, background: r.c}} />
              <span
                style={{
                  width: 220,
                  fontFamily: FONT.mono,
                  fontSize: 26,
                  color: COLOR.text,
                }}
              >
                {r.dir}
              </span>
              <span style={{fontSize: 26, color: COLOR.textDim}}>{r.zh}</span>
            </div>
          );
        })}
      </div>

      <div
        style={{
          position: 'absolute',
          left: 0,
          right: 0,
          top: 520,
          textAlign: 'center',
          fontSize: 40,
          color: COLOR.textFaint,
          opacity: ease(l, 120, 150) * (1 - out),
        }}
      >
        ↓
      </div>

      <div
        style={{
          position: 'absolute',
          left: 380,
          top: 616,
          width: 1160,
          height: 156,
          display: 'flex',
          alignItems: 'center',
          gap: 28,
          padding: '0 34px',
          borderRadius: 14,
          border: `1px solid ${COLOR.accent}`,
          background: COLOR.panel,
          opacity: resIn,
          transform: `translateY(${Math.round((1 - resIn) * 12)}px)`,
        }}
      >
        <div style={{display: 'flex', flexDirection: 'column', gap: 8}}>
          <span style={{fontFamily: FONT.mono, fontSize: 21, color: COLOR.textFaint}}>
            ~/.lumina/sop/
          </span>
          <span style={{fontFamily: FONT.mono, fontSize: 34, color: COLOR.text}}>
            rust-check.sop.yaml
          </span>
        </div>
        <div style={{marginLeft: 'auto', display: 'flex', gap: 12}}>
          {ROWS.map((r) => (
            <span
              key={r.dir}
              style={{
                padding: '8px 16px',
                borderRadius: 8,
                border: `1px solid ${r.c}`,
                fontSize: 20,
                color: COLOR.text,
              }}
            >
              {r.zh}
            </span>
          ))}
        </div>
      </div>
    </>
  );
};

// ---------------------------------------------------------------- ③ 一个文件三样东西

const YamlStage: React.FC<{l: number}> = ({l}) => {
  const band = l < 80 ? 0 : l < 170 ? 1 : 2;
  const inP = ease(l, 0, 16);

  return (
    <>
      <div
        style={{
          position: 'absolute',
          left: 90,
          top: 110,
          width: 1060,
          height: 790,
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

        <div style={{padding: '12px 0'}}>
          {YAML.map((row, i) => {
            const on = row.band === band;
            return (
              <div
                key={i}
                style={{
                  display: 'flex',
                  alignItems: 'center',
                  height: 37,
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
          top: 190,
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

// ---------------------------------------------------------------- ④ 分享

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

      <div style={{position: 'absolute', left: 110, top: 400}}>
        {card('我的电脑', aIn)}
      </div>

      <div style={{position: 'absolute', left: 1150, top: 400}}>
        {card('同事的电脑', bIn)}
      </div>

      {/* 中间那道箭头 */}
      <div
        style={{
          position: 'absolute',
          left: 800,
          top: 490,
          width: 320 * p,
          height: 2,
          background: COLOR.accent,
          opacity: aIn,
        }}
      />
      <div
        style={{
          position: 'absolute',
          left: 782 + 320 * p,
          top: 478,
          fontSize: 28,
          color: COLOR.accent,
          opacity: ease(l, 84, 100) * aIn,
        }}
      >
        ▶
      </div>

      {/* 飞过去的那个文件 */}
      <div
        style={{
          position: 'absolute',
          left: 800 + 300 * p,
          top: 462,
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
  const step = now.step as {type?: string; id?: string; text?: string; big?: boolean};
  const cur = step.id;
  // 这一步的相对帧（0 = 这一步起点）
  const l = now.d;

  // 幕间字卡：卡步骤进来淡入、出去淡出
  const CARD_FADE = 12;
  const isCard = step.type === 'card';
  const cardOp = isCard
    ? Math.min(
        interpolate(l, [0, CARD_FADE], [0, 1], CLAMP),
        interpolate(l, [now.dur - CARD_FADE, now.dur], [1, 0], CLAMP),
      )
    : 0;

  const fadeIn = interpolate(frame, [0, 15], [0, 1], CLAMP);

  return (
    <AbsoluteFill
      style={{backgroundColor: COLOR.bg, opacity: fadeIn, overflow: 'hidden'}}
    >
      <div style={{position: 'absolute', inset: 0, opacity: 1 - cardOp}}>
        {cur === 'merge' ? <MergeStage l={l} /> : null}
        {cur === 'yaml' ? <YamlStage l={l} /> : null}
        {cur === 'share' ? <ShareStage l={l} /> : null}
      </div>

      {/* 幕间字卡 */}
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
            fontSize: step.big ? 72 : 64,
            lineHeight: 1.3,
            letterSpacing: 4,
            color: COLOR.text,
            textAlign: 'center',
            transform: `translateY(${Math.round((1 - cardOp) * 10)}px)`,
          }}
        >
          {step.text}
        </div>
      </div>

      <StorySfx story={SOP_STORY} defs={SOP_DEFS} />
    </AbsoluteFill>
  );
};
