// 给业务前端接 AI —— 画面。
//
// 左：业务页面。右：Lumina。中间一条线是「注册」：页面主动连过去。
//
// 时间点分两层，都在 toolSdkSegs.ts / quantSegs.ts：
//   · 每节的时长 = 段表 total，章里 pause(XXX_FRAMES) 直接引用；
//   · 节内时间点一律查 S.at(name)，组件里不写绝对帧数字。
//
// 从「开始干活」起换成量化选股三节：lookup / compose / build（渲染在 QuantBench）。
// 颜色全部取自 theme.ts。

import React from 'react';
import {interpolate} from 'remotion';
import {COLOR, EASE, FONT, HEIGHT, WIDTH} from '../theme';
import {CasePage} from './CasePages';
import {BrowserFrame, LuminaFrame} from './kit';
import {QuantPanels} from './QuantBench';
import {
  CASE_INNER,
  CASES_SEG,
  CONNECT,
  MODE,
  NPM,
  OUTRO,
  TABS_SEG,
  WORLD,
} from './toolSdkSegs';
import {CASES, STEP, TOOLS} from './toolSdkActions';

const clamp = {extrapolateLeft: 'clamp', extrapolateRight: 'clamp'} as const;
const clamp01 = (v: number) => Math.max(0, Math.min(1, v));
const ease = (v: number) =>
  interpolate(clamp01(v), [0, 1], [0, 1], {...clamp, easing: EASE.out});

const rgba = (hex: string, a: number) => {
  const n = parseInt(hex.slice(1), 16);
  return `rgba(${(n >> 16) & 255}, ${(n >> 8) & 255}, ${n & 255}, ${a})`;
};

const BIZ = {x: 70, y: 220, w: 760, h: 700};
const LUM = {x: 990, y: 220, w: 860, h: 700};

const bubbleUser: React.CSSProperties = {
  alignSelf: 'flex-end',
  background: COLOR.bubbleUser,
  border: `1px solid ${COLOR.bubbleUserBorder}`,
  borderRadius: 14,
  padding: '12px 18px',
  fontSize: 21,
  color: COLOR.text,
};

// ── 段 0：npm ────────────────────────────────────────────────────────────

const NpmTerminal: React.FC<{t: number}> = ({t}) => {
  const enter = NPM.at('enter');
  const type = NPM.at('type');
  const done = t >= type.to;

  const fade = ease(clamp01((t - enter.from) / enter.dur));
  const typed = clamp01((t - type.from) / type.dur);
  const cmd = 'npm i @lumina-harness/plugin';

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
      <div style={{fontSize: 46, fontWeight: 700, color: COLOR.text, opacity: fade}}>
        如何将其他软件接入 Lumina
      </div>
      <div
        style={{
          width: 1120,
          padding: '32px 40px',
          borderRadius: 14,
          border: `1px solid ${COLOR.border}`,
          background: COLOR.bgSoft,
          opacity: fade,
        }}
      >
        <div
          style={{
            fontFamily: FONT.mono,
            fontSize: 19,
            color: COLOR.textFaint,
            marginBottom: 18,
          }}
        >
          ~/quant-web
        </div>
        <div style={{fontFamily: FONT.mono, fontSize: 28, color: COLOR.text}}>
          <span style={{color: COLOR.accent}}>$ </span>
          {cmd.slice(0, Math.round(cmd.length * typed))}
          <span style={{opacity: Math.floor(t / 12) % 2 === 0 ? 1 : 0}}>▌</span>
        </div>
        {done ? (
          <div
            style={{
              fontFamily: FONT.mono,
              fontSize: 21,
              color: COLOR.accentGreen,
              marginTop: 18,
            }}
          >
            added 1 package · @lumina-harness/plugin
          </div>
        ) : null}
      </div>
    </div>
  );
};

// ── 业务窗口（接入那几节用：只画个空页 + 连接按钮） ────────────────────

const BizWindow: React.FC<{step: number; t: number}> = ({step, t}) => {
  const connecting = step === STEP.connect && t >= CONNECT.at('idle').to && t < CONNECT.at('connecting').to;
  const connected =
    step > STEP.connect || (step === STEP.connect && t >= CONNECT.at('connecting').to);

  return (
    <BrowserFrame
      style={{
        position: 'absolute',
        left: BIZ.x,
        top: BIZ.y,
        width: BIZ.w,
        height: BIZ.h,
      }}
      tabTitle="策略工作台"
      tabApp="量化研究平台"
      url="https://quant.example.com/factor"
    >
      <div
        style={{
          display: 'flex',
          alignItems: 'center',
          justifyContent: 'space-between',
          padding: '14px 22px',
        }}
      >
        <span style={{fontSize: 18, color: COLOR.textDim}}>研究员 · 已登录</span>
        {connected ? (
          <span
            style={{
              fontFamily: FONT.mono,
              fontSize: 17,
              width: 168,
              padding: '6px 0',
              textAlign: 'center',
              borderRadius: 8,
              border: `1px solid ${COLOR.accentGreen}`,
              color: COLOR.accentGreen,
              background: rgba(COLOR.accentGreen, 0.12),
            }}
          >
            已注册 3 个工具
          </span>
        ) : (
          <span
            style={{
              fontFamily: FONT.mono,
              fontSize: 17,
              width: 168,
              padding: '6px 0',
              textAlign: 'center',
              borderRadius: 8,
              border: `1px solid ${connecting ? COLOR.accent : COLOR.border}`,
              color: connecting ? COLOR.accent : COLOR.textDim,
              background: connecting ? rgba(COLOR.accent, 0.16) : 'transparent',
            }}
          >
            连接 Lumina
          </span>
        )}
      </div>

      <div
        style={{
          padding: '6px 22px',
          display: 'flex',
          flexDirection: 'column',
          gap: 12,
        }}
      >
        {['因子库', '策略卡', '回测报告'].map((s) => (
          <div
            key={s}
            style={{
              padding: '14px 16px',
              borderRadius: 10,
              border: `1px solid ${COLOR.border}`,
              background: COLOR.panel,
              fontSize: 21,
              color: COLOR.textDim,
            }}
          >
            {s}
          </div>
        ))}
      </div>
    </BrowserFrame>
  );
};

// ── 模式配置 ────────────────────────────────────────────────────────────

const ModeConfig: React.FC<{t: number}> = ({t}) => {
  const tick = MODE.at('tick');
  const checked =
    t < tick.from ? 0 : Math.min(3, Math.floor((t - tick.from) / (tick.dur / 3)) + 1);
  return (
    <div style={{display: 'flex', flexDirection: 'column', gap: 14}}>
      <div style={{fontSize: 21, color: COLOR.textDim}}>模式 · 量化选股</div>
      {TOOLS.map((to, i) => {
        const on = i < checked;
        return (
          <div
            key={to.name}
            style={{
              display: 'flex',
              alignItems: 'center',
              gap: 14,
              padding: '12px 16px',
              borderRadius: 10,
              border: `1px solid ${on ? COLOR.accent : COLOR.border}`,
              background: on ? rgba(COLOR.accent, 0.1) : COLOR.panel,
            }}
          >
            <span
              style={{
                width: 22,
                height: 22,
                borderRadius: 5,
                border: `1px solid ${on ? COLOR.accent : COLOR.border}`,
                background: on ? COLOR.accent : 'transparent',
                display: 'flex',
                alignItems: 'center',
                justifyContent: 'center',
                fontSize: 15,
                color: COLOR.bgSoft,
              }}
            >
              {on ? '✓' : ''}
            </span>
            <span style={{fontFamily: FONT.mono, fontSize: 19, color: COLOR.text}}>
              {to.name}
            </span>
            <span style={{fontSize: 17, color: COLOR.textDim, marginLeft: 'auto'}}>
              {to.zh}
            </span>
          </div>
        );
      })}
    </div>
  );
};

const LuminaPanel: React.FC<{step: number; t: number}> = ({step, t}) => {
  let body: React.ReactNode = null;

  if (step === STEP.connect) {
    body =
      t < CONNECT.at('connecting').to ? (
        <div style={{fontSize: 21, color: COLOR.textFaint}}>还没连接任何客户端</div>
      ) : (
        <div style={{display: 'flex', flexDirection: 'column', gap: 12}}>
          {TOOLS.map((to) => (
            <div
              key={to.name}
              style={{
                display: 'flex',
                justifyContent: 'space-between',
                padding: '10px 14px',
                borderRadius: 9,
                border: `1px solid ${COLOR.border}`,
                background: COLOR.panel,
              }}
            >
              <span style={{fontFamily: FONT.mono, fontSize: 18, color: COLOR.text}}>
                {to.name}
              </span>
              <span style={{fontSize: 16, color: COLOR.textDim}}>{to.zh}</span>
            </div>
          ))}
        </div>
      );
  } else if (step === STEP.mode) {
    body = <ModeConfig t={t} />;
  }

  return (
    <LuminaFrame
      style={{
        position: 'absolute',
        left: LUM.x,
        top: LUM.y,
        width: LUM.w,
        height: LUM.h,
      }}
    >
      {body}
    </LuminaFrame>
  );
};

// ── 四个标签页 ───────────────────────────────────────────────────────────

const TABS = ['因子库', '策略卡', '回测报告', '持仓池'];

const TabWorld: React.FC<{t: number}> = ({t}) => {
  const line = TABS_SEG.at('line');
  const pick = TABS_SEG.at('pick');
  const p = ease(clamp01((t - line.from) / line.dur));
  const cur = Math.min(3, Math.floor(Math.max(0, t - pick.from) / (pick.dur / 4)));
  return (
    <div style={{position: 'absolute', inset: 0}}>
      <div
        style={{
          position: 'absolute',
          left: 0,
          right: 0,
          top: 140,
          textAlign: 'center',
          fontSize: 34,
          fontWeight: 700,
          color: COLOR.text,
        }}
      >
        每个浏览器标签页，注册一份自己的实例
      </div>

      <svg width={WIDTH} height={HEIGHT} style={{position: 'absolute', inset: 0}}>
        {TABS.map((_, i) => {
          const y1 = 300 + i * 130 + 55;
          const y2 = 340 + 440 * (0.2 + i * 0.2);
          const mx = (600 + 1200) / 2;
          return (
            <path
              key={i}
              d={`M 600 ${y1} C ${mx} ${y1}, ${mx} ${y2}, 1200 ${y2}`}
              fill="none"
              stroke={COLOR.accent}
              strokeWidth={2.5}
              opacity={0.85}
              pathLength={1}
              strokeDasharray={1}
              strokeDashoffset={1 - p}
            />
          );
        })}
      </svg>

      {TABS.map((label, i) => (
        <div
          key={label}
          style={{
            position: 'absolute',
            left: 80,
            top: 300 + i * 130,
            width: 520,
            height: 110,
            borderRadius: 12,
            border: `1.5px solid ${i === cur ? COLOR.accent : COLOR.border}`,
            background: i === cur ? rgba(COLOR.accent, 0.12) : COLOR.panel,
            display: 'flex',
            alignItems: 'center',
            padding: '0 24px',
            gap: 16,
            fontSize: 24,
            color: COLOR.text,
          }}
        >
          <span
            style={{width: 8, height: 8, borderRadius: 999, background: COLOR.accentGreen}}
          />
          {label}
          <span
            style={{
              marginLeft: 'auto',
              fontFamily: FONT.mono,
              fontSize: 16,
              color: COLOR.textFaint,
            }}
          >
            tab-{i + 1}
          </span>
        </div>
      ))}

      <div
        style={{
          position: 'absolute',
          left: 1200,
          top: 340,
          width: 620,
          height: 440,
          borderRadius: 14,
          border: `1.5px solid ${COLOR.border}`,
          background: COLOR.bgSoft,
          padding: '20px 22px',
        }}
      >
        <div style={{display: 'flex', alignItems: 'center', gap: 10, marginBottom: 16}}>
          <span
            style={{width: 8, height: 8, borderRadius: 999, background: COLOR.accentPurple}}
          />
          <span style={{fontSize: 20, fontWeight: 600}}>Lumina</span>
        </div>
        <div style={{fontSize: 18, color: COLOR.textDim, marginBottom: 12}}>已连接的实例</div>
        {TABS.map((label, i) => (
          <div
            key={label}
            style={{
              display: 'flex',
              justifyContent: 'space-between',
              padding: '10px 14px',
              borderRadius: 9,
              border: `1px solid ${i === cur ? COLOR.accent : COLOR.border}`,
              background: i === cur ? rgba(COLOR.accent, 0.1) : 'transparent',
              marginBottom: 8,
              fontSize: 19,
              color: COLOR.text,
            }}
          >
            <span>{label}</span>
            <span style={{fontFamily: FONT.mono, fontSize: 15, color: COLOR.textFaint}}>
              tab-{i + 1}
            </span>
          </div>
        ))}
      </div>
    </div>
  );
};

// ── 连线 ────────────────────────────────────────────────────────────────

const ConnectLine: React.FC<{p: number}> = ({p}) => {
  const x1 = BIZ.x + BIZ.w - 22;
  const y1 = BIZ.y + 52 + 14 + 17;
  const x2 = LUM.x;
  const y2 = LUM.y + 26;
  const mx = (x1 + x2) / 2;
  const d = `M ${x1} ${y1} C ${mx} ${y1}, ${mx} ${y2}, ${x2} ${y2}`;
  return (
    <svg
      width={WIDTH}
      height={HEIGHT}
      style={{position: 'absolute', inset: 0, pointerEvents: 'none'}}
    >
      <path
        d={d}
        fill="none"
        stroke={COLOR.accent}
        strokeWidth={3}
        pathLength={1}
        strokeDasharray={1}
        strokeDashoffset={1 - p}
      />
      <circle cx={x1} cy={y1} r={3} fill={COLOR.accent} />
      <circle cx={x2} cy={y2} r={p >= 1 ? 5 : 0} fill={COLOR.accent} />
    </svg>
  );
};

// ── 世界 ────────────────────────────────────────────────────────────────

const STEP_TITLE: Record<number, string> = {
  [STEP.world]: '页面主动连到 Lumina，注册自己的工具',
  [STEP.connect]: '页面主动连到 Lumina，注册自己的工具',
  [STEP.mode]: '在模式里勾选这个页面能用的工具',
  [STEP.lookup]: '查 · 让 AI 先把因子候选拉出来',
  [STEP.compose]: '选 · 因子打架的地方，要你拍板',
  [STEP.build]: '造 · 规则、权重、回测一次写出来',
};

const WorldTitle: React.FC<{step: number; t: number}> = ({step, t}) => {
  const text = STEP_TITLE[step];
  if (!text) return null;
  return (
    <div
      style={{
        position: 'absolute',
        left: 0,
        right: 0,
        top: 140,
        textAlign: 'center',
        fontSize: 34,
        fontWeight: 700,
        color: COLOR.text,
        opacity: ease(t / WORLD.at('in').dur),
      }}
    >
      {text}
    </div>
  );
};

/** 三节量化场景的甩镜头：先看右（用户说话 + 工具卡）→ 甩向左（看业务窗口） */
const QUANT_STEPS = new Set<number>([STEP.lookup, STEP.compose, STEP.build]);

const World: React.FC<{step: number; t: number}> = ({step, t}) => {
  if (step === STEP.tabs) return <TabWorld t={t} />;

  if (QUANT_STEPS.has(step)) {
    const segId = step === STEP.lookup ? 'lookup' : step === STEP.compose ? 'compose' : 'build';
    const hand = CASE_INNER.at('hand');
    // 甩过去的时间点从各自的段表里取（工具卡结束→看业务窗口）
    const toBench =
      step === STEP.lookup ? 96 : step === STEP.compose ? 92 : 92;
    const f =
      t < toBench
        ? 1
        : t < toBench + hand.dur
          ? 1 - ease((t - toBench) / hand.dur)
          : 0;
    return (
      <>
        <WorldTitle step={step} t={t} />
        <QuantPanels
          step={segId as 'lookup' | 'compose' | 'build'}
          t={t}
          focus={f}
        />
      </>
    );
  }

  // 接入那几节：两边一样大，连接线在 connect 那节画
  const scL = 1 - 0.2 * Math.max(0, 0.5 - 0.5);
  const scR = 1 - 0.2 * Math.max(0, 0.5 - 0.5);

  return (
    <>
      <WorldTitle step={step} t={t} />
      <div
        style={{
          position: 'absolute',
          inset: 0,
          transform: `scale(${scL})`,
          transformOrigin: `${BIZ.x + BIZ.w / 2}px ${BIZ.y + BIZ.h / 2}px`,
        }}
      >
        <BizWindow step={step} t={t} />
      </div>
      <div
        style={{
          position: 'absolute',
          inset: 0,
          transform: `scale(${scR})`,
          transformOrigin: `${LUM.x + LUM.w / 2}px ${LUM.y + LUM.h / 2}px`,
        }}
      >
        <LuminaPanel step={step} t={t} />
      </div>
      {step === STEP.connect && t >= CONNECT.at('line').from ? (
        <ConnectLine p={ease(clamp01((t - CONNECT.at('line').from) / CONNECT.at('line').dur))} />
      ) : null}
    </>
  );
};

// ── 五个快切场景 ─────────────────────────────────────────────────────────

const CaseFlip: React.FC<{t: number}> = ({t}) => {
  const per = CASES_SEG.at('c1').dur;
  const i = Math.min(CASES.length - 1, Math.floor(t / per));
  const lt = t - i * per;
  const c = CASES[i];

  const hand = CASE_INNER.at('hand');
  const f = ease((lt - hand.from) / hand.dur);
  const scL = 1 - 0.2 * Math.max(0, f - 0.5);
  const scR = 1 - 0.2 * Math.max(0, 0.5 - f);

  return (
    <>
      <div
        style={{
          position: 'absolute',
          left: BIZ.x,
          top: 150,
          fontFamily: FONT.mono,
          fontSize: 20,
          letterSpacing: 4,
          color: COLOR.accent,
        }}
      >
        {c.kicker}
      </div>

      <div
        style={{
          position: 'absolute',
          left: BIZ.x,
          top: BIZ.y,
          width: BIZ.w,
          height: BIZ.h,
          transform: `scale(${scL})`,
          transformOrigin: 'center center',
        }}
      >
        <CasePage c={c} lt={lt} />
      </div>

      <LuminaFrame
        style={{
          position: 'absolute',
          left: LUM.x,
          top: LUM.y,
          width: LUM.w,
          height: LUM.h,
          transform: `scale(${scR})`,
          transformOrigin: 'center center',
        }}
      >
        <div style={{display: 'flex', flexDirection: 'column', gap: 12}}>
          <div style={bubbleUser}>{c.say}</div>
          {lt >= 14 ? (
            <div
              style={{
                borderRadius: 10,
                border: `1px solid ${COLOR.border}`,
                borderLeft: `3px solid ${COLOR.accent}`,
                background: COLOR.panel,
                padding: '14px 18px',
              }}
            >
              <div style={{display: 'flex', justifyContent: 'space-between'}}>
                <span style={{fontFamily: FONT.mono, fontSize: 19, color: COLOR.accent}}>
                  {c.tool}
                </span>
                <span style={{fontSize: 15, color: COLOR.accentGreen}}>已执行</span>
              </div>
              <div style={{fontSize: 19, color: COLOR.text, marginTop: 8}}>{c.reply}</div>
            </div>
          ) : null}
        </div>
      </LuminaFrame>
    </>
  );
};

// ── 收尾 ────────────────────────────────────────────────────────────────

const OUTRO_LINES = [
  '不入侵你的业务系统，只是把前端操作能力接入给 AI',
  '无需改造你的后端接口和权限系统',
  '当然，你也可以直接把服务端注册到 Lumina',
];

const Outro: React.FC<{t: number}> = ({t}) => (
  <div
    style={{
      position: 'absolute',
      inset: 0,
      display: 'flex',
      flexDirection: 'column',
      alignItems: 'center',
      justifyContent: 'center',
      gap: 34,
    }}
  >
    {OUTRO_LINES.map((l, i) => {
      const seg = OUTRO.at(`l${i + 1}`);
      const p = ease(clamp01((t - seg.from) / seg.dur));
      const last = i === OUTRO_LINES.length - 1;
      return (
        <div
          key={l}
          style={{
            fontSize: last ? 30 : 40,
            color: last ? COLOR.textDim : COLOR.text,
            opacity: p,
            transform: `translateY(${Math.round((1 - p) * 10)}px)`,
          }}
        >
          {l}
        </div>
      );
    })}
  </div>
);

// ── 总装 ────────────────────────────────────────────────────────────────

const WORLD_SEGS = new Set(['world', 'connect', 'tabs', 'mode', 'lookup', 'compose', 'build']);

export const ToolSdk: React.FC<{seg: string; t: number}> = ({seg, t}) => {
  const step = STEP[seg as keyof typeof STEP];
  const inWorld = WORLD_SEGS.has(seg);

  return (
    <div style={{position: 'absolute', inset: 0, fontFamily: FONT.family, color: COLOR.text}}>
      {step === STEP.npm ? <NpmTerminal t={t} /> : null}
      {step === STEP.cases ? <CaseFlip t={t} /> : null}
      {step === STEP.outro ? <Outro t={t} /> : null}
      {inWorld ? <World step={step} t={t} /> : null}
    </div>
  );
};
