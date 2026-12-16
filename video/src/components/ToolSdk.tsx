// 给业务前端接 AI —— 画面。
//
// 左：业务页面。右：Lumina。中间一条线是「注册」：页面主动连过去。
// 全片只有一个状态（讲到第几步），画面里所有进度都由 time 算。
//
// 颜色全部取自 theme.ts。

import React from 'react';
import {interpolate} from 'remotion';
import {COLOR, EASE, FONT, HEIGHT, WIDTH} from '../theme';
import {CasePage} from './CasePages';
import {McpDiagram} from './McpDiagram';
import {SuggestionCards} from './SuggestionCards';
import {
  CASES,
  FIELDS,
  STEP,
  TOOLS,
  USER_TYPING,
} from './toolSdkActions';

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
  const fade = ease(t / 18);
  const typed = clamp01((t - 16) / 56);
  const done = t >= 92;
  const cmd = 'npm i @agent/plugin-sdk';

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
          ~/oa-web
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
            added 1 package · @agent/plugin-sdk
          </div>
        ) : null}
      </div>
    </div>
  );
};

// ── 业务页面 ─────────────────────────────────────────────────────────────

const BizWindow: React.FC<{step: number; t: number}> = ({step, t}) => {
  const connected = step > STEP.connect || (step === STEP.connect && t >= 120);
  const connecting = step === STEP.connect && t >= 20 && t < 120;

  const previewing = step === STEP.run && t >= 60 && t < 210;
  const reviewing = step === STEP.run && t >= 210 && t < 380;
  const submitting = step === STEP.run && t >= 470 && t < 560;
  const submitted = step === STEP.run && t >= 560;

  const aiFilled =
    step === STEP.run
      ? Math.max(0, Math.min(3, Math.floor((t - 380) / 26)))
      : step === STEP.peek
        ? 3
        : 0;

  const valueOf = (i: number): string => {
    if (i === USER_TYPING) {
      return step === STEP.peek && t >= 300 ? '回老家办事，已交接给李明' : '回老家办事';
    }
    return i < aiFilled ? FIELDS[i].value : '';
  };

  return (
    <div
      style={{
        position: 'absolute',
        left: BIZ.x,
        top: BIZ.y,
        width: BIZ.w,
        height: BIZ.h,
        borderRadius: 14,
        border: `1.5px solid ${COLOR.border}`,
        background: COLOR.bgSoft,
        overflow: 'hidden',
        display: 'flex',
        flexDirection: 'column',
      }}
    >
      {/* 顶栏 */}
      <div
        style={{
          height: 52,
          flexShrink: 0,
          display: 'flex',
          alignItems: 'center',
          gap: 12,
          padding: '0 22px',
          borderBottom: `1px solid ${COLOR.border}`,
          background: COLOR.surface2,
        }}
      >
        <span
          style={{width: 8, height: 8, borderRadius: 999, background: COLOR.accentGreen}}
        />
        <span style={{fontSize: 19, fontWeight: 600}}>OA 协同办公</span>
        <span style={{fontSize: 15, color: COLOR.textFaint}}>请假申请</span>
      </div>

      {/* 状态行 */}
      <div
        style={{
          display: 'flex',
          alignItems: 'center',
          justifyContent: 'space-between',
          padding: '14px 22px',
        }}
      >
        <span style={{fontSize: 18, color: COLOR.textDim}}>张三 · 已登录</span>
        {connected ? (
          <span
            style={{
              fontFamily: FONT.mono,
              fontSize: 17,
              width: 132,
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
              width: 132,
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

      {/* 表单 */}
      <div style={{padding: '6px 22px', display: 'flex', flexDirection: 'column', gap: 12}}>
        {FIELDS.map((f, i) => {
          const hot = previewing;
          return (
            <div
              key={f.key}
              style={{
                display: 'flex',
                alignItems: 'center',
                gap: 16,
                padding: '12px 16px',
                borderRadius: 10,
                border: `1px solid ${hot ? COLOR.accent : COLOR.border}`,
                background: hot ? rgba(COLOR.accent, 0.1) : COLOR.panel,
              }}
            >
              <span style={{width: 110, fontSize: 19, color: COLOR.textDim}}>{f.label}</span>
              <span style={{fontSize: 21, color: valueOf(i) ? COLOR.text : COLOR.textFaint}}>
                {valueOf(i) || '—'}
              </span>
              {hot ? (
                <span
                  style={{
                    marginLeft: 'auto',
                    fontSize: 15,
                    fontFamily: FONT.mono,
                    color: i === USER_TYPING ? COLOR.accentWarm : COLOR.accent,
                  }}
                >
                  {i === USER_TYPING ? '来自你正在填的' : 'AI 填'}
                </span>
              ) : null}
            </div>
          );
        })}
      </div>

      <div
        style={{
          marginTop: 'auto',
          display: 'flex',
          justifyContent: 'flex-end',
          padding: '20px 22px',
        }}
      >
        <span
          style={{
            padding: '10px 26px',
            borderRadius: 10,
            border: `1px solid ${submitting ? COLOR.accent : COLOR.border}`,
            background: submitting ? rgba(COLOR.accent, 0.18) : 'transparent',
            fontSize: 21,
            color: submitted ? COLOR.textFaint : COLOR.text,
          }}
        >
          提交申请
        </span>
      </div>

      {/* 审核框 */}
      {reviewing ? (
        <div
          style={{
            position: 'absolute',
            left: 90,
            right: 90,
            top: 250,
            borderRadius: 14,
            border: `1.5px solid ${COLOR.accent}`,
            background: COLOR.panel,
            padding: '24px 28px',
            boxShadow: `0 18px 40px ${COLOR.shadowStrong}`,
          }}
        >
          <div style={{fontSize: 24, fontWeight: 700, color: COLOR.text}}>提交确认</div>
          <div style={{fontSize: 19, color: COLOR.textDim, marginTop: 10}}>
            确认提交这条请假申请？
          </div>
          <div
            style={{
              display: 'flex',
              justifyContent: 'flex-end',
              gap: 14,
              marginTop: 22,
            }}
          >
            <span
              style={{
                padding: '8px 20px',
                borderRadius: 8,
                border: `1px solid ${COLOR.border}`,
                fontSize: 19,
                color: COLOR.textDim,
              }}
            >
              取消
            </span>
            <span
              style={{
                padding: '8px 20px',
                borderRadius: 8,
                border: `1px solid ${COLOR.accent}`,
                background: t >= 320 ? rgba(COLOR.accent, 0.28) : 'transparent',
                fontSize: 19,
                color: COLOR.text,
              }}
            >
              提交
            </span>
          </div>
        </div>
      ) : null}

      {/* 提交回执 */}
      {submitted ? (
        <div
          style={{
            position: 'absolute',
            left: 90,
            right: 90,
            bottom: 90,
            borderRadius: 10,
            border: `1px solid ${COLOR.accentGreen}`,
            background: rgba(COLOR.accentGreen, 0.12),
            padding: '14px 18px',
            fontSize: 19,
            color: COLOR.text,
          }}
        >
          ✓ OA-20240603-1024 已创建，流转至直属主管
        </div>
      ) : null}
    </div>
  );
};

// ── Lumina 面板 ──────────────────────────────────────────────────────────

const RunChat: React.FC<{t: number}> = ({t}) => {
  const done = t >= 560;
  return (
    <div style={{display: 'flex', flexDirection: 'column', gap: 12}}>
      <div style={bubbleUser}>帮我请个年假</div>
      {t >= 20 ? (
        <div
          style={{
            borderRadius: 10,
            border: `1px solid ${COLOR.border}`,
            borderLeft: `3px solid ${COLOR.accent}`,
            background: COLOR.panel,
            padding: '14px 18px',
          }}
        >
          <div
            style={{
              display: 'flex',
              justifyContent: 'space-between',
              alignItems: 'center',
            }}
          >
            <span style={{fontFamily: FONT.mono, fontSize: 19, color: COLOR.accent}}>
              oa.leave.create
            </span>
            <span
              style={{
                fontSize: 15,
                color: done ? COLOR.accentGreen : COLOR.accentWarm,
              }}
            >
              {done ? '已执行' : '待审核'}
            </span>
          </div>
          <div
            style={{
              fontFamily: FONT.mono,
              fontSize: 19,
              color: COLOR.text,
              marginTop: 8,
            }}
          >
            请年假 3 天，从 6/3 起
          </div>
          {done ? (
            <div style={{fontSize: 17, color: COLOR.textDim, marginTop: 6}}>
              ↩ OA-20240603-1024 已创建
            </div>
          ) : null}
        </div>
      ) : null}
      {t >= 600 ? (
        <div style={{fontSize: 21, color: COLOR.text}}>已提交，流转至直属主管。</div>
      ) : null}
    </div>
  );
};

const PeekChat: React.FC<{t: number}> = ({t}) => (
  <div style={{display: 'flex', flexDirection: 'column', gap: 12}}>
    <div style={bubbleUser}>帮我看看这份理由写得怎么样</div>
    {t >= 20 ? (
      <div
        style={{
          borderRadius: 10,
          border: `1px solid ${COLOR.border}`,
          borderLeft: `3px solid ${COLOR.accentGreen}`,
          background: COLOR.panel,
          padding: '12px 16px',
          display: 'flex',
          justifyContent: 'space-between',
        }}
      >
        <span style={{fontFamily: FONT.mono, fontSize: 19, color: COLOR.accentGreen}}>
          oa.form.read
        </span>
        <span style={{fontSize: 15, color: COLOR.textDim}}>只读 · 免审核</span>
      </div>
    ) : null}
    {t >= 60 ? <SuggestionCards t={t - 60} /> : null}
  </div>
);

const ModeConfig: React.FC<{t: number}> = ({t}) => {
  const checked = t < 30 ? 0 : Math.min(3, Math.floor((t - 30) / 30) + 1);
  return (
    <div style={{display: 'flex', flexDirection: 'column', gap: 14}}>
      <div style={{fontSize: 21, color: COLOR.textDim}}>模式 · Flow 相关功能自动开发</div>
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
      t < 120 ? (
        <div style={{fontSize: 21, color: COLOR.textFaint}}>还没连接任何客户端</div>
      ) : (
        <div style={{display: 'flex', flexDirection: 'column', gap: 12}}>
          <div style={{fontSize: 20, color: COLOR.accentGreen}}>已注册 3 个工具</div>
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
  } else if (step === STEP.run) {
    body = <RunChat t={t} />;
  } else if (step === STEP.peek) {
    body = <PeekChat t={t} />;
  }

  return (
    <div
      style={{
        position: 'absolute',
        left: LUM.x,
        top: LUM.y,
        width: LUM.w,
        height: LUM.h,
        borderRadius: 14,
        border: `1.5px solid ${COLOR.border}`,
        background: COLOR.bgSoft,
        overflow: 'hidden',
        display: 'flex',
        flexDirection: 'column',
      }}
    >
      <div
        style={{
          height: 52,
          flexShrink: 0,
          display: 'flex',
          alignItems: 'center',
          gap: 12,
          padding: '0 22px',
          borderBottom: `1px solid ${COLOR.border}`,
          background: COLOR.surface2,
        }}
      >
        <span
          style={{width: 8, height: 8, borderRadius: 999, background: COLOR.accentPurple}}
        />
        <span style={{fontSize: 19, fontWeight: 600}}>Lumina</span>
        <span style={{fontSize: 15, color: COLOR.textFaint}}>上下文</span>
      </div>
      <div style={{flex: 1, padding: '20px 22px', overflow: 'hidden'}}>{body}</div>
    </div>
  );
};

// ── 四个标签页 ───────────────────────────────────────────────────────────

const TABS = ['OA · 请假申请', 'OA · 报销', 'OA · 用章', 'OA · 加班'];

const TabWorld: React.FC<{t: number}> = ({t}) => {
  const p = ease((t - 30) / 60);
  const cur = Math.min(3, Math.floor(Math.max(0, t - 120) / 30));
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
  // 从「连接 Lumina」那个按钮的中心出发，连到 Lumina 的标题栏
  const x1 = BIZ.x + BIZ.w - 22 - 66;
  const y1 = BIZ.y + 52 + 14 + 17;
  const x2 = LUM.x + 46;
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

// 双面板上方那行「这一步在干什么」的标题。
// 面板顶在 y=220，空白区是 0~220，标题压在 140 这一行。
const STEP_TITLE: Record<number, string> = {
  [STEP.world]: '页面主动连到 Lumina，注册自己的工具',
  [STEP.connect]: '页面主动连到 Lumina，注册自己的工具',
  [STEP.mode]: '在模式里勾选这个页面能用的工具',
  [STEP.run]: '在 Lumina 里用刚才注册的工具',
  [STEP.peek]: '读完当前表单，给三条建议',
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
        opacity: ease(t / 20),
      }}
    >
      {text}
    </div>
  );
};

const World: React.FC<{step: number; t: number}> = ({step, t}) => {
  if (step === STEP.tabs) return <TabWorld t={t} />;

  // 谁在动，谁放大；另一边缩一档、压暗
  const f =
    step === STEP.mode
      ? 1
      : step === STEP.run
        ? ease((t - 590) / 16)
        : step === STEP.peek
          ? 1 - ease((t - 290) / 16)
          : 0.5;

  const scL = 1 - 0.2 * Math.max(0, f - 0.5);
  const scR = 1 - 0.2 * Math.max(0, 0.5 - f);
  const opL = 1 - 0.9 * Math.max(0, f - 0.5);
  const opR = 1 - 0.9 * Math.max(0, 0.5 - f);

  return (
    <>
      <WorldTitle step={step} t={t} />
      <div
        style={{
          position: 'absolute',
          inset: 0,
          transform: `scale(${scL})`,
          transformOrigin: `${BIZ.x + BIZ.w / 2}px ${BIZ.y + BIZ.h / 2}px`,
          opacity: opL,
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
          opacity: opR,
        }}
      >
        <LuminaPanel step={step} t={t} />
      </div>
      {step === STEP.connect && t >= 60 ? (
        <ConnectLine p={ease((t - 60) / 60)} />
      ) : null}
    </>
  );
};

// ── 五个快切场景 ─────────────────────────────────────────────────────────

const CaseFlip: React.FC<{t: number}> = ({t}) => {
  const per = 112;
  const i = Math.min(CASES.length - 1, Math.floor(t / per));
  const lt = t - i * per;
  const c = CASES[i];

  // 前段看左边（页面在变），后段看右边
  const f = ease((lt - 70) / 16);
  const scL = 1 - 0.2 * Math.max(0, f - 0.5);
  const scR = 1 - 0.2 * Math.max(0, 0.5 - f);
  const opL = 1 - 0.9 * Math.max(0, f - 0.5);
  const opR = 1 - 0.9 * Math.max(0, 0.5 - f);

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

      {/* 左：业务页面 */}
      <div
        style={{
          position: 'absolute',
          left: BIZ.x,
          top: BIZ.y,
          width: BIZ.w,
          height: BIZ.h,
          transform: `scale(${scL})`,
          transformOrigin: 'center center',
          opacity: opL,
        }}
      >
        <CasePage c={c} lt={lt} />
      </div>

      {/* 右：Lumina */}
      <div
        style={{
          position: 'absolute',
          left: LUM.x,
          top: LUM.y,
          width: LUM.w,
          height: LUM.h,
          borderRadius: 14,
          border: `1.5px solid ${COLOR.border}`,
          background: COLOR.bgSoft,
          overflow: 'hidden',
          display: 'flex',
          flexDirection: 'column',
          transform: `scale(${scR})`,
          transformOrigin: 'center center',
          opacity: opR,
        }}
      >
        <div
          style={{
            height: 52,
            flexShrink: 0,
            display: 'flex',
            alignItems: 'center',
            gap: 12,
            padding: '0 22px',
            borderBottom: `1px solid ${COLOR.border}`,
            background: COLOR.surface2,
          }}
        >
          <span
            style={{width: 8, height: 8, borderRadius: 999, background: COLOR.accentPurple}}
          />
          <span style={{fontSize: 19, fontWeight: 600}}>Lumina</span>
          <span style={{fontSize: 15, color: COLOR.textFaint}}>上下文</span>
        </div>

        <div
          style={{
            flex: 1,
            padding: '20px 22px',
            display: 'flex',
            flexDirection: 'column',
            gap: 12,
          }}
        >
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
      </div>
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
      const p = ease((t - i * 32) / 26);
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

const WORLD_SEGS = new Set(['world', 'connect', 'tabs', 'mode', 'run', 'peek']);

export const ToolSdk: React.FC<{seg: string; t: number}> = ({seg, t}) => {
  const step = STEP[seg as keyof typeof STEP];
  const inWorld = WORLD_SEGS.has(seg);

  return (
    <div style={{position: 'absolute', inset: 0, fontFamily: FONT.family, color: COLOR.text}}>
      {step === STEP.npm ? <NpmTerminal t={t} /> : null}
      {step === STEP.mcp ? <McpDiagram t={t} /> : null}
      {step === STEP.cases ? <CaseFlip t={t} /> : null}
      {step === STEP.outro ? <Outro t={t} /> : null}
      {inWorld ? <World step={step} t={t} /> : null}
    </div>
  );
};
