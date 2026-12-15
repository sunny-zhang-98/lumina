// 场景切换演示：一条工具调用，从消息列表里长成一整屏的策略面板。
//
// 重点只有一个 —— 转场本身。
// 不用缩放图片，也不用交叉溶解：卡片自己的矩形在变（位置、宽高全是插值），
// 所以文字从头到尾是正的；两种形态的内容按进度前后交接。
//
// 三拍：列表长出来 → 框住那条调用 → 它长成一屏。
// 不依赖任何别的组件，20 秒内能看懂的写法。

import React from 'react';
import {AbsoluteFill, Audio, Easing, interpolate, Sequence, useCurrentFrame} from 'remotion';
import {COLOR, FONT} from '../theme';
import {SFX_CLICK, SFX_CUT, SFX_SPARK} from '../sfx';
import {IDEA_LIST} from '../components/transitionIdeas';
import {SceneCaption} from '../components/SceneCaption';

// ---------------------------------------------------------------- 时间点

/** ② 开始推近卡片内部 */
const LEAVE = 270;
/** ③ 代码铺满 */
const CODE_IN = 350;
/** ④ 开始从上往下擦到判定 */
const WIPE = 440;
/** ⑤ 判定铺满 */
const VERDICT = 520;
/** ⑥ 硬切回列表 */
const CUT = 600;

/** ⑦ 画廊：同一对画面的六种切法 */
const GAL = 700;
const FX_DUR = 110;

const DUR = GAL + IDEA_LIST.length * FX_DUR;
export const TOOL_MORPH_FRAMES = DUR;

const CLAMP = {extrapolateLeft: 'clamp', extrapolateRight: 'clamp'} as const;
/** 转场曲线：起步稳、中段快、末段收 */
const MORPH = Easing.bezier(0.5, 0, 0.12, 1);

const lerp = (a: number, b: number, p: number) => a + (b - a) * p;

/** 卡片在两个场景里的矩形 —— 变的就是这四个数 */
const FROM = {x: 330, y: 470, w: 900, h: 116};
const TO = {x: 260, y: 140, w: 1400, h: 800};

const rgba = (hex: string, a: number) => {
  const n = parseInt(hex.slice(1), 16);
  return `rgba(${(n >> 16) & 255}, ${(n >> 8) & 255}, ${n & 255}, ${a})`;
};

/** 卡片之外的那几条消息 */
const LINES = [
  {who: '你', text: '清掉旧的 dist，然后重新构建', y: 158},
  {who: 'Lumina', text: '好，先删再构建。', y: 292},
  {who: 'Lumina', text: '删除要你点一下，构建我可以直接跑。', y: 646},
  {who: '你', text: '那就快点', y: 790},
];

const LUA = [
  'function check(params)',
  '  local cmd = params.cmd or ""',
  '  if cmd:match("rm%s+%-rf") then',
  '    return "deny: 递归删除"',
  '  end',
  '  return "pass"',
  'end',
];

const CHIPS = ['no-rm', 'block-publish'];

const Chip: React.FC<{name: string; on?: boolean}> = ({name, on}) => (
  <span
    style={{
      fontFamily: FONT.mono,
      fontSize: 18,
      padding: '6px 12px',
      borderRadius: 7,
      color: on ? COLOR.accentRed : COLOR.textDim,
      border: `1px solid ${rgba(on ? COLOR.accentRed : COLOR.textDim, 0.45)}`,
      background: on ? rgba(COLOR.accentRed, 0.12) : 'transparent',
    }}
  >
    {name}
  </span>
);

// ---------------------------------------------------------------- 后面的转场

/** ② 推近之后：Lua 铺满一屏 */
const CodeScene: React.FC<{t: number; p: number}> = ({t, p}) => {
  const lit = interpolate(t, [LEAVE + 30, CODE_IN + 50], [0, LUA.length], CLAMP);
  return (
    <div
      style={{
        position: 'absolute',
        inset: 0,
        opacity: p,
        background: rgba(COLOR.bg, p),
        display: 'flex',
        alignItems: 'center',
        justifyContent: 'center',
      }}
    >
      <div
        style={{
          width: 1180,
          fontFamily: FONT.mono,
          fontSize: 34,
          lineHeight: 1.8,
          transform: `scale(${0.88 + p * 0.12})`,
        }}
      >
        {LUA.map((line, i) => {
          const hit = line.includes('rm%s');
          const deny = line.includes('deny');
          const on = i <= lit;
          return (
            <div
              key={i}
              style={{
                whiteSpace: 'pre',
                color: !on
                  ? rgba(COLOR.textFaint, 0.3)
                  : deny
                    ? COLOR.accentRed
                    : hit
                      ? COLOR.accentWarm
                      : COLOR.textDim,
              }}
            >
              {line}
            </div>
          );
        })}
      </div>
    </div>
  );
};

/** 「拒绝」按钮的位置 —— 鼠标要落在它正中间 */
const REJECT = {x: 430, y: 560, w: 132, h: 64};

/** ③ 从上往下擦出来的一屏：判定 */
const VerdictScene: React.FC<{p: number}> = ({p}) => {
  const f = interpolate(p, [0.55, 1], [0, 1], CLAMP);
  const rise = `translateY(${Math.round((1 - f) * 16)}px)`;
  return (
    <div
      style={{
        position: 'absolute',
        inset: 0,
        clipPath: `inset(0 0 ${(1 - p) * 100}% 0)`,
        background: COLOR.bg,
      }}
    >
      <div
        style={{
          position: 'absolute',
          left: 430,
          top: 300,
          opacity: f,
          transform: rise,
          display: 'flex',
          flexDirection: 'column',
          gap: 26,
        }}
      >
        <div style={{fontSize: 26, color: COLOR.textFaint, fontFamily: FONT.mono}}>
          fs.run_command · $ rm -rf dist
        </div>
        <div style={{fontSize: 96, fontWeight: 700, color: COLOR.accentRed, lineHeight: 1}}>
          deny
        </div>
        <div style={{fontSize: 32, color: COLOR.textDim}}>
          no-rm 命中：递归删除 —— 转人工确认
        </div>
      </div>

      <div
        style={{
          position: 'absolute',
          left: REJECT.x,
          top: REJECT.y,
          display: 'flex',
          gap: 16,
          opacity: f,
          transform: rise,
        }}
      >
        <div
          style={{
            width: REJECT.w,
            height: REJECT.h,
            borderRadius: 10,
            fontSize: 26,
            color: COLOR.accentRed,
            border: `1px solid ${rgba(COLOR.accentRed, 0.5)}`,
            background: rgba(COLOR.accentRed, 0.12),
            display: 'flex',
            alignItems: 'center',
            justifyContent: 'center',
          }}
        >
          拒绝
        </div>
        <div
          style={{
            padding: '0 32px',
            height: REJECT.h,
            borderRadius: 10,
            fontSize: 26,
            color: COLOR.textDim,
            border: `1px solid ${rgba(COLOR.textDim, 0.45)}`,
            display: 'flex',
            alignItems: 'center',
          }}
        >
          仍然执行
        </div>
      </div>
    </div>
  );
};

// ---------------------------------------------------------------- 点击动效（本 demo 专用）

/** 往外散的光点：方向均匀铺开，速度各不相同才不像复制粘贴 */
const SPARK = Array.from({length: 14}, (_, i) => ({
  a: (i / 14) * Math.PI * 2 + ((i * 29) % 40) / 100,
  k: 0.68 + ((i * 53) % 62) / 100,
  s: 3 + ((i * 31) % 32) / 10,
}));

/**
 * 一次完整的点击：从旁边显形靠过去 → 按下缩小、松开弹回 → 光点四散。
 *
 * 时间点（绝对帧）：
 *   524–552 靠近并显现
 *   552–566 按下（缩）→ 抬起
 *   566 起  光点散开 + 鼠标回弹
 */
const ClickFx: React.FC<{t: number; x: number; y: number}> = ({t, x, y}) => {
  const near = interpolate(t, [524, 552], [0, 1], {
    ...CLAMP,
    easing: Easing.out(Easing.cubic),
  });
  if (near <= 0) return null;

  const press = Math.sin(Math.min(1, Math.max(0, (t - 552) / 14)) * Math.PI);
  const gap = Math.max(0, t - 566);
  const burst = Math.min(1, gap / 30);
  const pop = t < 566 ? 0 : Math.sin(Math.min(1, gap / 18) * Math.PI);

  // 显形：从右下角探出来，慢慢靠到按钮中心
  const cx = x + 84 * (1 - near);
  const cy = y + 66 * (1 - near);

  const opacity = near * 0.95;
  const scale = 1 - press * 0.16 + pop * 0.14;

  return (
    <div style={{position: 'absolute', inset: 0, pointerEvents: 'none'}}>
      {gap > 0 && burst < 1 ? (
        <>
          {/* 一圈涟漪 */}
          <div
            style={{
              position: 'absolute',
              left: x - 46,
              top: y - 46,
              width: 92,
              height: 92,
              borderRadius: '50%',
              border: `2px solid ${COLOR.accentRed}`,
              opacity: (1 - burst) * 0.5,
              transform: `scale(${0.3 + burst * 1.7})`,
            }}
          />
          {/* 中心的亮点 */}
          <div
            style={{
              position: 'absolute',
              left: x - 11,
              top: y - 11,
              width: 22,
              height: 22,
              borderRadius: '50%',
              background: COLOR.accentWarm,
              opacity: (1 - burst) * 0.85,
              transform: `scale(${0.4 + burst * 1.5})`,
            }}
          />
          {/* 四散的光点 */}
          {SPARK.map((s, i) => {
            const p = Math.min(1, burst / s.k);
            const r = 12 + 118 * Math.sqrt(p);
            const size = s.s * (1 - p * 0.55);
            return (
              <div
                key={i}
                style={{
                  position: 'absolute',
                  left: x + Math.cos(s.a) * r - size / 2,
                  top: y + Math.sin(s.a) * r - size / 2,
                  width: size,
                  height: size,
                  borderRadius: '50%',
                  background: i % 3 === 0 ? COLOR.accentWarm : COLOR.accentRed,
                  opacity: (1 - p) * 0.9,
                }}
              />
            );
          })}
        </>
      ) : null}

      {/* 箭头本体 */}
      <svg
        width={30}
        height={30}
        viewBox="0 0 24 24"
        style={{
          position: 'absolute',
          left: cx,
          top: cy,
          opacity,
          transform: `scale(${scale.toFixed(3)})`,
          transformOrigin: '0 0',
          filter: 'drop-shadow(0 2px 5px rgba(0,0,0,0.65))',
        }}
      >
        <path
          d="M4 2 L4 19.4 L8.7 14.9 L11.7 21.4 L14.8 20 L11.7 13.4 L17.9 13.4 Z"
          fill="#F2F4F8"
          stroke="#0B0D12"
          strokeWidth={1.15}
          strokeLinejoin="round"
        />
      </svg>
    </div>
  );
};

/** ④ 硬切回来：列表还在，这条已经拒了 */
const ReturnScene: React.FC<{t: number}> = ({t}) => {
  const inn = interpolate(t, [0, 12], [0, 1], CLAMP);
  return (
    <AbsoluteFill
      style={{backgroundColor: COLOR.bg, fontFamily: FONT.family, opacity: inn}}
    >
      <div
        style={{
          position: 'absolute',
          left: FROM.x - 20,
          top: 96,
          fontSize: 24,
          color: COLOR.textFaint,
          letterSpacing: 1,
        }}
      >
        会话 · 3 轮
      </div>

      {LINES.map((l, i) => {
        const mine = l.who === '你';
        return (
          <div
            key={i}
            style={{
              position: 'absolute',
              left: FROM.x,
              top: l.y,
              width: FROM.w,
              display: 'flex',
              justifyContent: mine ? 'flex-end' : 'flex-start',
            }}
          >
            <div
              style={{
                maxWidth: 620,
                padding: '14px 20px',
                borderRadius: 12,
                fontSize: 26,
                color: mine ? COLOR.text : COLOR.textDim,
                background: mine ? rgba(COLOR.accent, 0.12) : COLOR.bgSoft,
                border: `1px solid ${rgba(mine ? COLOR.accent : COLOR.border, 0.5)}`,
              }}
            >
              {l.text}
            </div>
          </div>
        );
      })}

      <div
        style={{
          position: 'absolute',
          left: FROM.x,
          top: FROM.y,
          width: FROM.w,
          height: FROM.h,
          borderRadius: 16,
          background: COLOR.bgSoft,
          border: `1px solid ${rgba(COLOR.textDim, 0.4)}`,
          display: 'flex',
          alignItems: 'center',
          gap: 18,
          padding: '0 24px',
          opacity: 0.75,
        }}
      >
        <div
          style={{
            width: 42,
            height: 42,
            borderRadius: 10,
            background: rgba(COLOR.textFaint, 0.14),
            border: `1px solid ${rgba(COLOR.textFaint, 0.4)}`,
            color: COLOR.textFaint,
            fontSize: 22,
            fontWeight: 700,
            display: 'flex',
            alignItems: 'center',
            justifyContent: 'center',
          }}
        >
          ×
        </div>
        <div style={{display: 'flex', flexDirection: 'column', gap: 6}}>
          <div style={{fontSize: 26, color: COLOR.textDim}}>run_command</div>
          <div style={{fontFamily: FONT.mono, fontSize: 22, color: COLOR.textFaint}}>
            $ rm -rf dist
          </div>
        </div>
        <div style={{marginLeft: 'auto', fontSize: 20, color: COLOR.textFaint}}>已拒绝</div>
      </div>
    </AbsoluteFill>
  );
};

/**
 * 整段的音效轨：只跟时间点绑定，不关心画面。
 * 用的是 sfx.ts 里合成好的 data URI，想换真实素材改那一处就行。
 */
const Sfx: React.FC = () => (
  <>
    <Sequence from={550} durationInFrames={20} layout="none">
      <Audio src={SFX_CLICK} volume={0.72} />
    </Sequence>
    <Sequence from={566} durationInFrames={40} layout="none">
      <Audio src={SFX_SPARK} volume={0.6} />
    </Sequence>
    <Sequence from={600} durationInFrames={26} layout="none">
      <Audio src={SFX_CUT} volume={0.55} />
    </Sequence>
  </>
);

/**
 * 画廊：同一对画面，六种切法轮着来。
 * 每种只吃一个 0..1 的进度，所以能按固定节拍排。
 */
const Gallery: React.FC<{t: number}> = ({t}) => {
  const i = Math.min(IDEA_LIST.length - 1, Math.floor(t / FX_DUR));
  const local = t - i * FX_DUR;
  const p = interpolate(local, [14, 88], [0, 1], CLAMP);
  const fx = IDEA_LIST[i];

  return (
    <AbsoluteFill style={{backgroundColor: COLOR.bg, fontFamily: FONT.family}}>
      {fx.render(p, local)}

      <div style={{position: 'absolute', left: 70, top: 62}}>
        <div style={{fontSize: 40, fontWeight: 700, color: COLOR.text}}>{fx.name}</div>
        <div style={{fontSize: 24, color: COLOR.textFaint, marginTop: 8}}>{fx.hint}</div>
      </div>

      <div
        style={{
          position: 'absolute',
          right: 70,
          top: 70,
          fontSize: 24,
          color: COLOR.textFaint,
          fontFamily: FONT.mono,
        }}
      >
        {i + 1} / {IDEA_LIST.length}
      </div>
    </AbsoluteFill>
  );
};

export const ToolMorphDemo: React.FC = () => {
  const frame = useCurrentFrame();

  // ⑦ 画廊：同一对画面还能怎么切
  if (frame >= GAL)
    return (
      <>
        <Sfx />
        <Gallery t={frame - GAL} />
      </>
    );

  // ⑥ 硬切回列表：换一整套画面
  if (frame >= CUT)
    return (
      <>
        <Sfx />
        <ReturnScene t={frame - CUT} />
      </>
    );

  // 转场进度：整段的唯一变量
  const q = interpolate(frame, [58, 138], [0, 1], {...CLAMP, easing: MORPH});

  // ② 推近卡片内部 → 代码浮现
  const zoom = interpolate(frame, [LEAVE, CODE_IN], [0, 1], {
    ...CLAMP,
    easing: Easing.bezier(0.55, 0, 0.3, 1),
  });
  const codeIn = interpolate(frame, [LEAVE + 24, CODE_IN], [0, 1], CLAMP);

  // ③ 从上往下擦到判定
  const wipe = interpolate(frame, [WIPE, VERDICT], [0, 1], {...CLAMP, easing: MORPH});

  // 内容交接：列表版先退，策略版后进
  const aOut = interpolate(q, [0, 0.42], [1, 0], CLAMP);
  const bIn = interpolate(q, [0.46, 0.92], [0, 1], CLAMP);

  // 框住那条调用：转场之前先亮一下
  const pick = interpolate(frame, [30, 46, 58], [0, 1, 0.55], CLAMP);

  const r = {
    x: lerp(FROM.x, TO.x, q),
    y: lerp(FROM.y, TO.y, q),
    w: lerp(FROM.w, TO.w, q),
    h: lerp(FROM.h, TO.h, q),
  };

  const caption =
    frame < LEAVE
      ? q < 0.5
        ? '它要调一个工具 —— 先把参数递过去'
        : '策略不是开关，是可以点开看的 Lua'
      : frame < CODE_IN
        ? '再往里推一层 —— 看它怎么判'
        : frame < WIPE
          ? '一段 Lua：命中就 deny，返回的字符串就是结论'
          : frame < CUT
            ? '结论回到调用方：拒绝，转人工'
            : '';

  return (
    <AbsoluteFill style={{backgroundColor: COLOR.bg, fontFamily: FONT.family}}>
      <Sfx />

      {/* 背景：其它内容随转场后撤、压暗 */}
      <div
        style={{
          position: 'absolute',
          inset: 0,
          opacity: 1 - q * 0.86,
          transform: `scale(${1 - q * 0.03})`,
          transformOrigin: `${FROM.x + FROM.w / 2}px ${FROM.y + FROM.h / 2}px`,
        }}
      >
        <div
          style={{
            position: 'absolute',
            left: FROM.x - 20,
            top: 96,
            fontSize: 24,
            color: COLOR.textFaint,
            letterSpacing: 1,
          }}
        >
          会话 · 3 轮
        </div>

        {LINES.map((l, i) => {
          const inn = interpolate(frame, [i * 6, i * 6 + 18], [0, 1], {
            ...CLAMP,
            easing: Easing.out(Easing.quad),
          });
          const mine = l.who === '你';
          return (
            <div
              key={i}
              style={{
                position: 'absolute',
                left: FROM.x,
                top: l.y,
                width: FROM.w,
                opacity: inn,
                transform: `translateY(${Math.round((1 - inn) * 10)}px)`,
                display: 'flex',
                justifyContent: mine ? 'flex-end' : 'flex-start',
              }}
            >
              <div
                style={{
                  maxWidth: 620,
                  padding: '14px 20px',
                  borderRadius: 12,
                  fontSize: 26,
                  color: mine ? COLOR.text : COLOR.textDim,
                  background: mine ? rgba(COLOR.accent, 0.12) : COLOR.bgSoft,
                  border: `1px solid ${rgba(mine ? COLOR.accent : COLOR.border, 0.5)}`,
                }}
              >
                {l.text}
              </div>
            </div>
          );
        })}
      </div>

      {/* 主体：同一个卡片，矩形在两套坐标之间插值 */}
      <div
        style={{
          position: 'absolute',
          left: r.x,
          top: r.y,
          width: r.w,
          height: r.h,
          borderRadius: 16,
          background: COLOR.bgSoft,
          border: `2px solid ${rgba(COLOR.accentRed, 0.35 + q * 0.45 + pick * 0.2)}`,
          boxShadow: `0 0 ${40 + q * 70}px ${rgba(COLOR.accentRed, 0.08 + q * 0.14)}`,
          overflow: 'hidden',
          // ② 推近：卡片整体放大、淡出，由代码那一屏接手
          opacity: 1 - codeIn,
          transform: `scale(${1 + zoom * 1.6})`,
          transformOrigin: 'center center',
        }}
      >
        {/* 形态一：消息列表里的工具调用 */}
        <div
          style={{
            position: 'absolute',
            inset: 0,
            opacity: aOut,
            display: 'flex',
            alignItems: 'center',
            gap: 18,
            padding: '0 24px',
          }}
        >
          <div
            style={{
              width: 42,
              height: 42,
              borderRadius: 10,
              background: rgba(COLOR.accentRed, 0.16),
              border: `1px solid ${rgba(COLOR.accentRed, 0.5)}`,
              color: COLOR.accentRed,
              fontSize: 22,
              fontWeight: 700,
              display: 'flex',
              alignItems: 'center',
              justifyContent: 'center',
            }}
          >
            !
          </div>
          <div style={{display: 'flex', flexDirection: 'column', gap: 6}}>
            <div style={{fontSize: 26, color: COLOR.text}}>run_command</div>
            <div style={{fontFamily: FONT.mono, fontSize: 22, color: COLOR.textDim}}>
              $ rm -rf dist
            </div>
          </div>
          <div style={{marginLeft: 'auto', fontSize: 20, color: COLOR.accentWarm}}>待确认</div>
        </div>

        {/* 形态二：整屏的策略面板 */}
        <div
          style={{
            position: 'absolute',
            inset: 0,
            opacity: bIn,
            padding: '46px 54px',
            display: 'flex',
            flexDirection: 'column',
            gap: 26,
            transform: `translateY(${Math.round((1 - bIn) * 14)}px)`,
          }}
        >
          <div style={{display: 'flex', alignItems: 'baseline', gap: 18}}>
            <span style={{fontSize: 46, fontWeight: 700, color: COLOR.text}}>fs.run_command</span>
            <span style={{fontSize: 24, color: COLOR.textFaint}}>执行 shell 命令</span>
          </div>

          <div style={{display: 'flex', alignItems: 'center', gap: 16, fontSize: 24}}>
            <span style={{color: COLOR.textDim}}>auto_run</span>
            <span
              style={{
                position: 'relative',
                width: 54,
                height: 26,
                borderRadius: 13,
                background: rgba(COLOR.textFaint, 0.25),
                border: `1px solid ${rgba(COLOR.textFaint, 0.5)}`,
              }}
            >
              <span
                style={{
                  position: 'absolute',
                  left: 3,
                  top: 3,
                  width: 20,
                  height: 20,
                  borderRadius: 10,
                  background: COLOR.textDim,
                }}
              />
            </span>
            <span style={{color: COLOR.textFaint, fontSize: 22}}>关 —— 走黑名单</span>
          </div>

          <div style={{display: 'flex', alignItems: 'center', gap: 12}}>
            <span style={{fontSize: 24, color: COLOR.textDim, marginRight: 6}}>黑名单</span>
            {CHIPS.map((c, i) => (
              <Chip key={c} name={c} on={i === 0} />
            ))}
          </div>

          <div
            style={{
              flex: 1,
              borderRadius: 12,
              background: COLOR.bg,
              border: `1px solid ${COLOR.border}`,
              padding: '20px 26px',
              fontFamily: FONT.mono,
              fontSize: 22,
              lineHeight: 1.65,
              color: COLOR.textDim,
              overflow: 'hidden',
            }}
          >
            {LUA.map((line, i) => {
              const hit = line.includes('rm%s');
              const deny = line.includes('deny');
              const inn = interpolate(q, [0.62 + i * 0.03, 0.72 + i * 0.03], [0, 1], CLAMP);
              return (
                <div
                  key={i}
                  style={{
                    opacity: inn,
                    color: deny ? COLOR.accentRed : hit ? COLOR.accentWarm : COLOR.textDim,
                    whiteSpace: 'pre',
                  }}
                >
                  {line}
                </div>
              );
            })}
          </div>

          <div style={{display: 'flex', alignItems: 'center', gap: 14, fontSize: 24}}>
            <span style={{color: COLOR.textFaint}}>判定</span>
            <span style={{color: COLOR.accentRed, fontWeight: 600}}>deny</span>
            <span style={{color: COLOR.textDim}}>递归删除 —— 转人工确认</span>
          </div>
        </div>
      </div>

      {/* ② 推近之后：代码铺满 */}
      <CodeScene t={frame} p={codeIn} />

      {/* ③ 擦开：判定 */}
      <VerdictScene p={wipe} />

      {/* ④ 这里点一下「拒绝」——演示专用的一套点击动效 */}
      <ClickFx t={frame} x={REJECT.x + REJECT.w / 2} y={REJECT.y + REJECT.h / 2} />

      {/* 字幕：这段是手写分段，不是 story，直接用 text */}
      <SceneCaption text={caption} />
    </AbsoluteFill>
  );
};
