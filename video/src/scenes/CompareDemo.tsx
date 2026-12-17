// 对比其他 Agent：Claude SDK / DSH / Lumina。
//
//   ① 聚焦 Claude SDK：黑盒 —— 能控制的点太少（三个「改不了」逐条亮）
//   ② 聚焦 DSH：改 UI / 改循环都要写代码；插件能把宿主搞崩（裂开）
//   ③ 回到 Lumina：改流程，不写代码；插件崩溃不了宿主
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

const S = {blackbox: 1, dsh: 2, lumina: 3} as const;

export const COMPARE_DEFS: Partial<Record<Action['type'], ActionDef<Action>>> = {
  go: {frames: 0, sfx: null},
};

// 每大段自己一张时间表：段内每个动画点是一条 step，帧数只写在这里。
// 段长 = 段 story 的 frames（算出来的），组件靠 at(id) / progressOf 查，不手写帧数。

export const BB_STORY = makeStory<State, Action>(EMPTY, reduce, COMPARE_DEFS, [
  {id: 'bb-title', frames: 10, type: 'go', step: S.blackbox},
  {id: 'bb-box', frames: 10, type: 'go', step: S.blackbox},
  {id: 'bb-note', frames: 30, type: 'go', step: S.blackbox},
  {id: 'bb-rows', frames: 90, type: 'go', step: S.blackbox},
]);

export const DSH_STORY = makeStory<State, Action>(EMPTY, reduce, COMPARE_DEFS, [
  {id: 'dsh-title', frames: 18, type: 'go', step: S.dsh},
  {id: 'dsh-rows', frames: 26, type: 'go', step: S.dsh},
  {id: 'dsh-host', frames: 30, type: 'go', step: S.dsh},
  {id: 'dsh-plugins', frames: 18, type: 'go', step: S.dsh},
  {id: 'dsh-crack', frames: 20, type: 'go', step: S.dsh},
]);

export const LUMINA_STORY = makeStory<State, Action>(EMPTY, reduce, COMPARE_DEFS, [
  {id: 'lum-title', frames: 18, type: 'go', step: S.lumina},
  {id: 'lum-rows', frames: 342, type: 'go', step: S.lumina},
]);

/** 章级只排三段，段长一律取段 story 算出来的 frames，不手写 */
export const COMPARE_STORY = makeStory<State, Action>(EMPTY, reduce, COMPARE_DEFS, [
  {id: 'blackbox', frames: BB_STORY.frames, type: 'go', step: S.blackbox},
  {id: 'dsh', frames: DSH_STORY.frames, type: 'go', step: S.dsh},
  {id: 'lumina', frames: LUMINA_STORY.frames, type: 'go', step: S.lumina},
]);

export const COMPARE_DEMO_FRAMES = COMPARE_STORY.frames;

// ---------------------------------------------------------------- 共用的列头

const NAMES = {
  claude: 'Claude SDK',
  dsh: 'DSH',
  lumina: 'Lumina',
} as const;

// ---------------------------------------------------------------- ② 黑盒

const BROKEN = [
  {k: '看不到', d: '它在想什么、下一步做什么，全是内部状态'},
  {k: '改不了', d: 'loop / prompt 结构藏在 SDK 里，接不上自己的流程'},
  {k: '放不了', d: '审批、策略、上下文清理，都得自己另造一套'},
];

const BlackboxStage: React.FC<{l: number}> = ({l}) => {
  const p = BB_STORY.progressOf(l, 'bb-box');
  // 三条缺陷：整段一条 step，按行分摊
  const rows = BB_STORY.at('bb-rows');
  const rowFrames = rows.dur / BROKEN.length;
  const rowEase = (i: number) => {
    const from = rows.from + i * rowFrames;
    return ease(l, from, from + rowFrames);
  };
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
          opacity: ease(l, BB_STORY.at('bb-title').from, BB_STORY.at('bb-title').to),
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
          opacity: ease(l, BB_STORY.at('bb-box').from, BB_STORY.at('bb-box').to),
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
          opacity: ease(l, BB_STORY.at('bb-note').from, BB_STORY.at('bb-note').to),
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
          const a = rowEase(i);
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
  const crack = ease(l, DSH_STORY.at('dsh-crack').from, DSH_STORY.at('dsh-crack').to);
  // 三行：整个出现过程一条 step，按行分摊
  const rows = DSH_STORY.at('dsh-rows');
  const rowFrames = rows.dur / DSH_ROWS.length;
  const rowEase = (i: number) => {
    const from = rows.from + i * rowFrames;
    return ease(l, from, from + rowFrames);
  };
  // 四个插件：整段一条 step，按插件分摊
  const plugs = DSH_STORY.at('dsh-plugins');
  const plugFrames = plugs.dur / 4;
  const plugEase = (i: number) => {
    const from = plugs.from + i * plugFrames;
    return ease(l, from, from + plugFrames);
  };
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
          opacity: ease(l, DSH_STORY.at('dsh-title').from, DSH_STORY.at('dsh-title').to),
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
          const a = rowEase(i);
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
          opacity: ease(l, DSH_STORY.at('dsh-host').from, DSH_STORY.at('dsh-host').to),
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
            const a = plugEase(i);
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
  {k: '尝试各种Agent设计', v: '改 SOP 就行，不用碰一行代码'},
  {k: '重复操作流程化', v: '相比skills，SOP流可以将固定流程模板化，思维引导链模板化'},
  {k: '用现成的界面', v: '不重做 UI插件 —— 直接把你现有的页面注册成Lumina的工具'},
  {k: '接自己的工具', v: '能改业务系统前端代码，就引入lumina注册工具的npm包, 注册工具；不会就 Lua 包一层浏览器自动化'},
  {k: '工具定义能力更强', v: '参数可视化html模板、参数单行文字模板、预执行、结果的 HTML 渲染模板，你可以清楚的看到每个工具的输入输出'},
  {k: '上下文自己管', v: '哪条留、哪条删、哪条压缩，压缩和简写窗口在哪里，都可以由你定'},
  {k: '策略你说了算', v: '放不放行、危险怎么拦，一条条写死；模式随时切换'},
  {k: '跑不崩', v: '工具是注册进来的，不是塞进宿主 —— 没有插件崩溃这回事'},
];

const LuminaStage: React.FC<{l: number}> = ({l}) => {
  // 八行：整段一条 step，按行分摊
  const rows = LUMINA_STORY.at('lum-rows');
  const rowFrames = rows.dur / LUMINA_ROWS.length;
  const rowEase = (i: number) => {
    const from = rows.from + i * rowFrames;
    return ease(l, from, from + rowFrames);
  };
  return (
  <>
    <div
      style={{
        position: 'absolute',
        left: 96,
        top: 130,
        fontFamily: FONT.mono,
        fontSize: 30,
        color: COLOR.accent,
        opacity: ease(l, LUMINA_STORY.at('lum-title').from, LUMINA_STORY.at('lum-title').to),
      }}
    >
      {NAMES.lumina}
    </div>

    <div
      style={{
        position: 'absolute',
        left: 96,
        top: 210,
        width: 1720,
        display: 'flex',
        flexDirection: 'column',
        gap: 14,
      }}
    >
      {LUMINA_ROWS.map((r, i) => {
        const a = rowEase(i);
        return (
          <div
            key={r.k}
            style={{
              height: 84,
              display: 'flex',
              alignItems: 'center',
              gap: 20,
              padding: '0 34px',
              opacity: a,
              transform: rise(a),
            }}
          >
            <span style={{fontSize: 28, color: COLOR.accent, width: 300}}>{r.k}</span>
            <span style={{fontSize: 25, color: COLOR.textDim}}>{r.v}</span>
          </div>
        );
      })}
    </div>
  </>);
  };

// ---------------------------------------------------------------- 组件

export const CompareDemo: React.FC = () => {
  const frame = useCurrentFrame();
  const fadeIn = interpolate(frame, [0, 15], [0, 1], CLAMP);
  // 当前这一步：它的 id 决定画哪个舞台，相对帧 l 决定舞台内部进度
  const st = COMPARE_STORY.now(frame);
  const cur = (st.step as {id?: string}).id;
  const l = st.d;

  const stage =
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
