// 对比其他 Agent：Claude SDK / DSH / Lumina。
//
//   ① 三张卡并排，两句话把差别说清
//   ② 聚焦 Claude SDK：黑盒 —— 能控制的点太少（三个「改不了」逐条亮）
//   ③ 聚焦 DSH：改 UI / 改循环都要写代码；插件能把宿主搞崩（裂开）
//   ④ 回到 Lumina：改流程，不写代码；插件崩溃不了宿主
//
// 不点击、无光标、state 只有一个 step。
// 颜色全部取自 theme.ts，动画只有 opacity + 整像素 translateY。

import React from 'react';
import {AbsoluteFill, interpolate, useCurrentFrame} from 'remotion';
import {COLOR, EASE, FONT} from '../theme';
import {StorySfx} from '../components/StorySfx';
import {makeStory, type ActionDef} from '../timeline/timeline';

const CLAMP = {extrapolateLeft: 'clamp', extrapolateRight: 'clamp'} as const;
const ease = (t: number, a: number, b: number) =>
  interpolate(t, [a, b], [0, 1], {...CLAMP, easing: EASE.out});

/** 整像素位移，避免中文亚像素重采样 */
const rise = (a: number, d = 10) => `translateY(${Math.round((1 - a) * d)}px)`;

const rgba = (hex: string, a: number) => {
  const n = parseInt(hex.slice(1), 16);
  return `rgba(${(n >> 16) & 255}, ${(n >> 8) & 255}, ${n & 255}, ${a})`;
};

type State = {step: number; since: number};
type Action = {type: 'go'; step: number};

const EMPTY: State = {step: 0, since: 0};
const reduce = (_s: State, a: Action, at = 0): State => ({step: a.step, since: at});

const S = {board: 0, blackbox: 1, dsh: 2, lumina: 3} as const;

export const COMPARE_DEFS: Partial<Record<Action['type'], ActionDef<Action>>> = {
  go: {frames: 0, sfx: null},
};

export const COMPARE_STORY = makeStory<State, Action>(EMPTY, reduce, COMPARE_DEFS, [
  {id: 'board', frames: 300, type: 'go', step: S.board},
  {id: 'blackbox', frames: 300, type: 'go', step: S.blackbox},
  {id: 'dsh', frames: 360, type: 'go', step: S.dsh},
  {id: 'lumina', frames: 300, type: 'go', step: S.lumina},
]);

export const COMPARE_DEMO_FRAMES = COMPARE_STORY.frames;

// ---------------------------------------------------------------- 共用的列头

const NAMES = {
  claude: 'Claude SDK',
  dsh: 'DSH',
  lumina: 'Lumina',
} as const;

// ---------------------------------------------------------------- ① 三张卡

const BOARD: {who: keyof typeof NAMES; d: string; c: string}[] = [
  {
    who: 'claude',
    c: COLOR.textDim,
    d: '整个过程看不见，能控制的点太少 —— 只能看着它跑。',
  },
  {
    who: 'dsh',
    c: COLOR.accentWarm,
    d: '能改 UI、能改循环 —— 但要自己写代码；插件一多，宿主容易被搞崩。',
  },
  {
    who: 'lumina',
    c: COLOR.accent,
    d: '全流程可见可改 —— 改的是流程不是代码；插件跑在独立进程里。',
  },
];

const BoardStage: React.FC<{l: number}> = ({l}) => (
  <>
    <div
      style={{
        position: 'absolute',
        left: 0,
        right: 0,
        top: 110,
        textAlign: 'center',
        fontFamily: FONT.mono,
        fontSize: 26,
        color: COLOR.textFaint,
        opacity: ease(l, 0, 18),
      }}
    >
      同类 Agent 对照
    </div>

    <div
      style={{
        position: 'absolute',
        left: 90,
        right: 90,
        top: 250,
        display: 'flex',
        gap: 26,
      }}
    >
      {BOARD.map((b, i) => {
        const a = ease(l, 8 + i * 14, 30 + i * 14);
        const hi = b.who === 'lumina';
        return (
          <div
            key={b.who}
            style={{
              flex: 1,
              height: 520,
              padding: '34px 32px',
              borderRadius: 16,
              border: `2px solid ${hi ? COLOR.accent : COLOR.border}`,
              background: hi ? rgba(COLOR.accent, 0.08) : COLOR.panel,
              opacity: a,
              transform: rise(a, 14),
            }}
          >
            <div
              style={{
                display: 'flex',
                alignItems: 'center',
                gap: 12,
              }}
            >
              <span
                style={{width: 14, height: 14, borderRadius: 4, background: b.c}}
              />
              <span
                style={{
                  fontFamily: FONT.mono,
                  fontSize: 30,
                  color: COLOR.text,
                  letterSpacing: 1,
                }}
              >
                {NAMES[b.who]}
              </span>
            </div>

            <div
              style={{
                marginTop: 28,
                fontSize: 26,
                lineHeight: 1.7,
                color: COLOR.textDim,
              }}
            >
              {b.d}
            </div>
          </div>
        );
      })}
    </div>
  </>
);

// ---------------------------------------------------------------- ② 黑盒

const BROKEN = [
  {k: '看不到', d: '它在想什么、下一步做什么，全是内部状态'},
  {k: '改不了', d: 'loop / prompt 结构藏在 SDK 里，接不上自己的流程'},
  {k: '放不了', d: '审批、策略、上下文清理，都得自己另造一套'},
];

const BlackboxStage: React.FC<{l: number}> = ({l}) => {
  const p = ease(l, 0, 40);
  return (
    <>
      <div
        style={{
          position: 'absolute',
          left: 96,
          top: 130,
          fontFamily: FONT.mono,
          fontSize: 30,
          color: COLOR.text,
          opacity: ease(l, 0, 18),
        }}
      >
        {NAMES.claude}
      </div>

      <div
        style={{
          position: 'absolute',
          left: 96,
          top: 260,
          width: 620,
          height: 460,
          borderRadius: 18,
          border: `2px solid ${COLOR.borderStrong}`,
          background: COLOR.bgSoft,
          display: 'flex',
          alignItems: 'center',
          justifyContent: 'center',
          opacity: ease(l, 6, 26),
        }}
      >
        {/* 黑盒本身：一个实心块，什么都没有 */}
        <div
          style={{
            width: 420,
            height: 260,
            borderRadius: 12,
            background: COLOR.text,
            opacity: 1 - 0.25 * p,
            display: 'flex',
            alignItems: 'center',
            justifyContent: 'center',
          }}
        >
          <span
            style={{
              fontFamily: FONT.mono,
              fontSize: 40,
              color: COLOR.bgSoft,
              letterSpacing: 2,
            }}
          >
            ?
          </span>
        </div>
      </div>

      <div
        style={{
          position: 'absolute',
          left: 96,
          top: 800,
          fontFamily: FONT.mono,
          fontSize: 24,
          color: COLOR.textFaint,
          opacity: ease(l, 40, 70),
        }}
      >
        能控制的点 → 太少
      </div>

      <div
        style={{
          position: 'absolute',
          left: 800,
          top: 200,
          width: 1010,
          display: 'flex',
          flexDirection: 'column',
          gap: 24,
        }}
      >
        {BROKEN.map((b, i) => {
          const a = ease(l, 50 + i * 34, 74 + i * 34);
          return (
            <div
              key={b.k}
              style={{
                padding: '26px 30px',
                borderRadius: 12,
                border: `1px solid ${COLOR.border}`,
                background: COLOR.panel,
                opacity: a,
                transform: rise(a),
              }}
            >
              <div
                style={{
                  display: 'flex',
                  alignItems: 'baseline',
                  gap: 18,
                }}
              >
                <span style={{fontSize: 30, color: COLOR.accentRed}}>{b.k}</span>
                <span style={{fontSize: 24, color: COLOR.textDim}}>{b.d}</span>
              </div>
            </div>
          );
        })}
      </div>
    </>
  );
};

// ---------------------------------------------------------------- ③ DSH

const DSH_ROWS = [
  {k: '改 UI', v: '要写代码', bad: true},
  {k: '改循环', v: '要写代码', bad: true},
  {k: '装插件', v: '插件与宿主同进程，能把它搞崩', bad: true},
];

const DshStage: React.FC<{l: number}> = ({l}) => {
  const crack = ease(l, 250, 300);
  return (
    <>
      <div
        style={{
          position: 'absolute',
          left: 96,
          top: 130,
          fontFamily: FONT.mono,
          fontSize: 30,
          color: COLOR.text,
          opacity: ease(l, 0, 18),
        }}
      >
        {NAMES.dsh}
      </div>

      <div
        style={{
          position: 'absolute',
          left: 96,
          top: 250,
          width: 760,
          display: 'flex',
          flexDirection: 'column',
          gap: 20,
        }}
      >
        {DSH_ROWS.map((r, i) => {
          const a = ease(l, 10 + i * 26, 34 + i * 26);
          return (
            <div
              key={r.k}
              style={{
                height: 96,
                display: 'flex',
                alignItems: 'center',
                gap: 22,
                padding: '0 30px',
                borderRadius: 12,
                border: `1px solid ${COLOR.border}`,
                background: COLOR.panel,
                opacity: a,
                transform: rise(a),
              }}
            >
              <span style={{fontSize: 28, color: COLOR.text, width: 160}}>
                {r.k}
              </span>
              <span style={{fontSize: 26, color: COLOR.accentRed}}>{r.v}</span>
            </div>
          );
        })}
      </div>

      {/* 宿主：装上插件之后裂开 */}
      <div
        style={{
          position: 'absolute',
          left: 1000,
          top: 250,
          width: 820,
          height: 560,
          borderRadius: 16,
          border: `2px solid ${crack > 0 ? COLOR.accentRed : COLOR.border}`,
          background: COLOR.panel,
          overflow: 'hidden',
          opacity: ease(l, 30, 54),
        }}
      >
        <div
          style={{
            height: 46,
            display: 'flex',
            alignItems: 'center',
            padding: '0 22px',
            borderBottom: `1px solid ${COLOR.border}`,
            background: COLOR.surface2,
            fontFamily: FONT.mono,
            fontSize: 18,
            color: COLOR.textDim,
          }}
        >
          DSH 宿主进程
        </div>

        <div style={{padding: '22px 24px', display: 'flex', flexDirection: 'column', gap: 14}}>
          {[
            'plugin-a',
            'plugin-b',
            'plugin-c',
            'plugin-d',
          ].map((p, i) => {
            const a = ease(l, 60 + i * 14, 84 + i * 14);
            return (
              <div
                key={p}
                style={{
                  height: 62,
                  borderRadius: 10,
                  border: `1px solid ${COLOR.border}`,
                  background: COLOR.bgSoft,
                  display: 'flex',
                  alignItems: 'center',
                  padding: '0 20px',
                  fontFamily: FONT.mono,
                  fontSize: 22,
                  color: COLOR.textDim,
                  opacity: a,
                  transform: rise(a, 8),
                }}
              >
                {p}
              </div>
            );
          })}
        </div>

        {/* 裂缝 */}
        <div
          style={{
            position: 'absolute',
            left: '50%',
            top: 0,
            bottom: 0,
            width: 2,
            background: COLOR.accentRed,
            opacity: crack,
          }}
        />

        <div
          style={{
            position: 'absolute',
            left: 0,
            right: 0,
            bottom: 34,
            textAlign: 'center',
            fontSize: 30,
            color: COLOR.accentRed,
            opacity: crack,
            transform: rise(crack, 8),
          }}
        >
          一个插件 = 整个宿主一起挂
        </div>
      </div>
    </>
  );
};

// ---------------------------------------------------------------- ④ Lumina

const LUMINA_ROWS = [
  {k: '改流程', v: '改 SOP 就行，不用写代码'},
  {k: '加插件', v: '插件独立进程，崩了不带走宿主'},
  {k: '看全程', v: '每个节点的输入输出都摆在你面前'},
];

const LuminaStage: React.FC<{l: number}> = ({l}) => (
  <>
    <div
      style={{
        position: 'absolute',
        left: 96,
        top: 130,
        fontFamily: FONT.mono,
        fontSize: 30,
        color: COLOR.accent,
        opacity: ease(l, 0, 18),
      }}
    >
      {NAMES.lumina}
    </div>

    <div
      style={{
        position: 'absolute',
        left: 96,
        top: 260,
        width: 1720,
        display: 'flex',
        flexDirection: 'column',
        gap: 20,
      }}
    >
      {LUMINA_ROWS.map((r, i) => {
        const a = ease(l, 8 + i * 26, 32 + i * 26);
        return (
          <div
            key={r.k}
            style={{
              height: 108,
              display: 'flex',
              alignItems: 'center',
              gap: 28,
              padding: '0 34px',
              borderRadius: 12,
              border: `1px solid ${COLOR.accent}`,
              background: rgba(COLOR.accent, 0.08),
              opacity: a,
              transform: rise(a),
            }}
          >
            <span style={{fontSize: 30, color: COLOR.text, width: 180}}>{r.k}</span>
            <span style={{fontSize: 26, color: COLOR.textDim}}>{r.v}</span>
          </div>
        );
      })}
    </div>
  </>
);

// ---------------------------------------------------------------- 组件

export const CompareDemo: React.FC = () => {
  const frame = useCurrentFrame();
  const fadeIn = interpolate(frame, [0, 15], [0, 1], CLAMP);
  // 当前这一步：它的 id 决定画哪个舞台，相对帧 l 决定舞台内部进度
  const st = COMPARE_STORY.now(frame);
  const cur = (st.step as {id?: string}).id;
  const l = st.d;

  const stage =
    cur === 'board' ? <BoardStage l={l} /> :
    cur === 'blackbox' ? <BlackboxStage l={l} /> :
    cur === 'dsh' ? <DshStage l={l} /> :
    cur === 'lumina' ? <LuminaStage l={l} /> : null;

  return (
    <AbsoluteFill
      style={{backgroundColor: COLOR.bg, opacity: fadeIn, overflow: 'hidden'}}
    >
      {stage}
      <StorySfx story={COMPARE_STORY} defs={COMPARE_DEFS} />
    </AbsoluteFill>
  );
};
