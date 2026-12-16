// 量化选股 · 三节的画面（查因子 / 冲突裁定 / 策略生成）。
//
// 这三节共用一套左右面板（左：策略工作台，右：Lumina），和前面几节一摸一样 ——
// 位置、缩放、甩镜头的时长都从 ToolSdk.tsx 传进来，这里只管「里面装什么」。
//
// 时间点一律查 quantSegs 的段表，组件里不写绝对帧数字。
// 颜色全部取自 theme.ts。

import React from 'react';
import {interpolate} from 'remotion';
import {COLOR, EASE, FONT} from '../theme';
import {BrowserFrame, LuminaFrame} from './kit';
import {
  BACKTEST,
  CONFLICTS,
  FACTORS,
  FACTOR_SKIPPED,
  FUNNEL,
  QUANT_BRAND,
  RULES,
  type Conflict,
} from './quantActions';
import {BACKTEST_INNER, BUILD, COMPOSE, CONFLICT_INNER, LOOKUP} from './quantSegs';

const clamp = {extrapolateLeft: 'clamp', extrapolateRight: 'clamp'} as const;
const clamp01 = (v: number) => Math.max(0, Math.min(1, v));
const ease = (v: number) =>
  interpolate(clamp01(v), [0, 1], [0, 1], {...clamp, easing: EASE.out});

const rgba = (hex: string, a: number) => {
  const n = parseInt(hex.slice(1), 16);
  return `rgba(${(n >> 16) & 255}, ${(n >> 8) & 255}, ${n & 255}, ${a})`;
};

const bubbleUser: React.CSSProperties = {
  alignSelf: 'flex-end',
  background: COLOR.bubbleUser,
  border: `1px solid ${COLOR.bubbleUserBorder}`,
  borderRadius: 14,
  padding: '12px 18px',
  fontSize: 21,
  color: COLOR.text,
};

const toolCard: React.CSSProperties = {
  borderRadius: 10,
  border: `1px solid ${COLOR.border}`,
  borderLeft: `3px solid ${COLOR.accent}`,
  background: COLOR.panel,
  padding: '14px 18px',
};

// ── 右侧 Lumina：三次工具调用共用的壳 ───────────────────────────────────

const ToolChat: React.FC<{
  say: string;
  tool: string;
  args: string;
  /** 工具卡出现帧（相对本节的 t） */
  cardAt: number;
  /** 工具卡「已执行」开始帧 */
  doneAt: number;
  /** 回执那一行出现帧 */
  receiptAt: number;
  receipt: string;
  /** 最后一句助手回复的出现帧 */
  sayAt: number;
  replyText: string;
  t: number;
}> = ({say, tool, args, cardAt, doneAt, receiptAt, receipt, sayAt, replyText, t}) => {
  const done = t >= doneAt;
  return (
    <div style={{display: 'flex', flexDirection: 'column', gap: 12}}>
      <div style={bubbleUser}>{say}</div>
      {t >= cardAt ? (
        <div style={toolCard}>
          <div style={{display: 'flex', justifyContent: 'space-between', alignItems: 'center'}}>
            <span style={{fontFamily: FONT.mono, fontSize: 19, color: COLOR.accent}}>{tool}</span>
            <span style={{fontSize: 15, color: done ? COLOR.accentGreen : COLOR.accentWarm}}>
              {done ? '已执行' : '待审核'}
            </span>
          </div>
          <div style={{fontFamily: FONT.mono, fontSize: 19, color: COLOR.text, marginTop: 8}}>
            {args}
          </div>
          {t >= receiptAt ? (
            <div style={{fontSize: 17, color: COLOR.textDim, marginTop: 6}}>↩ {receipt}</div>
          ) : null}
        </div>
      ) : null}
      {t >= sayAt ? (
        <div style={{fontSize: 21, color: COLOR.text}}>{replyText}</div>
      ) : null}
    </div>
  );
};

// ── ① 查：因子候选库（左边业务窗口） ─────────────────────────────────────

const FactorCard: React.FC<{i: number; picked: boolean; skipped: boolean; flash: number}> = ({
  i,
  picked,
  skipped,
  flash,
}) => {
  const f = FACTORS[i];
  const border = skipped ? COLOR.border : picked ? COLOR.accent : COLOR.border;
  return (
    <div
      style={{
        display: 'flex',
        alignItems: 'center',
        gap: 14,
        height: 86,
        padding: '0 18px',
        borderRadius: 10,
        border: `1px solid ${border}`,
        background: skipped ? COLOR.surface2 : picked ? rgba(COLOR.accent, 0.1) : COLOR.panel,
        opacity: skipped ? 0.5 : 1,
        transform: `translateY(${Math.round((1 - flash) * 6)}px)`,
      }}
    >
      <span
        style={{
          width: 26,
          height: 26,
          borderRadius: 6,
          border: `1px solid ${skipped ? COLOR.border : COLOR.accent}`,
          background: picked ? COLOR.accent : 'transparent',
          display: 'flex',
          alignItems: 'center',
          justifyContent: 'center',
          fontSize: 17,
          color: COLOR.bgSoft,
          flexShrink: 0,
        }}
      >
        {skipped ? '×' : picked ? '✓' : ''}
      </span>
      <div style={{display: 'flex', flexDirection: 'column', gap: 4, minWidth: 0}}>
        <span style={{fontSize: 21, color: COLOR.text, fontWeight: 600}}>{f.rule}</span>
        <span style={{fontSize: 16, color: COLOR.textDim}}>
          命中 {f.hits} · {f.note}
        </span>
      </div>
    </div>
  );
};

export const FactorBench: React.FC<{t: number}> = ({t}) => {
  const open = LOOKUP.at('open');
  const tick = LOOKUP.at('tick');
  const shown = ease((t - open.from) / open.dur);
  // 六个因子：逐个出场（每 14 帧），其中 4 个被勾、2 个被划过
  const per = tick.dur / FACTORS.length;
  const at = (i: number) => clamp01((t - tick.from - i * per) / per);
  const picked = (i: number) => !FACTOR_SKIPPED.includes(i) && at(i) > 0.75;
  const skipped = (i: number) => FACTOR_SKIPPED.includes(i) && at(i) > 0.75;

  return (
    <BrowserFrame
      style={{width: '100%', height: '100%'}}
      tabTitle={QUANT_BRAND.tabTitle}
      tabApp={QUANT_BRAND.tabApp}
      url={QUANT_BRAND.url}
    >
      <div style={{flex: 1, padding: '18px 20px', overflow: 'hidden', display: 'flex', flexDirection: 'column', gap: 14}}>
        <div style={{display: 'flex', alignItems: 'center', gap: 12}}>
          <span style={{fontSize: 21, fontWeight: 700, color: COLOR.text}}>因子候选库</span>
          <span style={{fontSize: 16, color: COLOR.textDim}}>全 A 股 · 近 5 年</span>
          <span style={{marginLeft: 'auto', fontSize: 17, color: COLOR.accent}}>
            已选 {FACTORS.filter((_, i) => picked(i)).length}
          </span>
        </div>

        <div style={{display: 'flex', flexDirection: 'column', gap: 10, opacity: shown}}>
          {FACTORS.map((f, i) => (
            <FactorCard
              key={f.id}
              i={i}
              picked={picked(i)}
              skipped={skipped(i)}
              flash={at(i)}
            />
          ))}
        </div>
      </div>
    </BrowserFrame>
  );
};

/** ① 右侧：Lumina 的工具卡 */
export const LookupChat: React.FC<{t: number}> = ({t}) => {
  const card = LOOKUP.at('card');
  const receipt = LOOKUP.at('receipt');
  return (
    <ToolChat
      t={t}
      say="帮我搭一套稳健成长的选股规则"
      tool="quant.factor.lookup"
      args='{ "style": "稳健成长", "universe": "全A股" }'
      cardAt={card.from}
      doneAt={receipt.from}
      receiptAt={receipt.from}
      receipt="6 个候选因子 · 已勾 4 个"
      sayAt={receipt.from + 26}
      replyText="挑好了 4 个因子，接下来查它们有没有打架。"
    />
  );
};

// ── ② 选：冲突清单（左边业务窗口） ─────────────────────────────────────

const VERDICT_TEXT: Record<Conflict['verdict'], string> = {
  adopt: '采纳建议',
  hold: '保留这条',
  mark: '标记风险',
};

const VERDICT_COLOR: Record<Conflict['verdict'], string> = {
  adopt: COLOR.accentGreen,
  hold: COLOR.accent,
  mark: COLOR.accentWarm,
};

const ConflictRow: React.FC<{i: number; lt: number}> = ({i, lt}) => {
  const c = CONFLICTS[i];
  const show = CONFLICT_INNER.at('show');
  const verdict = CONFLICT_INNER.at('verdict');
  const inner = clamp01((lt - show.from) / show.dur);
  const vAt = clamp01((lt - verdict.from) / verdict.dur);
  const levelColor = c.level === 'red' ? COLOR.accentRed : COLOR.accentWarm;

  return (
    <div
      style={{
        borderRadius: 10,
        border: `1px solid ${vAt > 0.5 ? VERDICT_COLOR[c.verdict] : COLOR.border}`,
        background: vAt > 0.5 ? rgba(VERDICT_COLOR[c.verdict], 0.08) : COLOR.panel,
        padding: '14px 18px',
        opacity: inner,
        transform: `translateY(${Math.round((1 - inner) * 6)}px)`,
      }}
    >
      <div style={{display: 'flex', alignItems: 'center', gap: 12}}>
        <span
          style={{
            width: 8,
            height: 8,
            borderRadius: 999,
            background: levelColor,
            flexShrink: 0,
          }}
        />
        <span style={{fontSize: 21, fontWeight: 600, color: COLOR.text}}>{c.pair}</span>
        <span style={{marginLeft: 'auto', fontSize: 17, color: COLOR.textDim}}>
          {vAt > 0.5 ? VERDICT_TEXT[c.verdict] : '待裁定'}
        </span>
      </div>
      <div style={{fontSize: 18, color: COLOR.textDim, marginTop: 8, lineHeight: 1.5}}>
        {c.result}
      </div>
      <div style={{fontSize: 18, color: COLOR.accent, marginTop: 6}}>→ {c.advice}</div>
    </div>
  );
};

export const ConflictBench: React.FC<{t: number}> = ({t}) => {
  const panel = COMPOSE.at('panel');
  const shown = ease((t - panel.from) / panel.dur);
  const rowAt = (i: number) => COMPOSE.at(`c${i + 1}`).from;

  return (
    <BrowserFrame
      style={{width: '100%', height: '100%'}}
      tabTitle="因子冲突检查"
      tabApp={QUANT_BRAND.tabApp}
      url="https://quant.example.com/conflict"
    >
      <div style={{flex: 1, padding: '18px 20px', overflow: 'hidden', display: 'flex', flexDirection: 'column', gap: 14}}>
        <div style={{display: 'flex', alignItems: 'center', gap: 12, opacity: shown}}>
          <span style={{fontSize: 21, fontWeight: 700, color: COLOR.text}}>因子冲突清单</span>
          <span style={{fontSize: 16, color: COLOR.textDim}}>4 个因子互相叠起来 · 3 处要你定</span>
        </div>

        <div style={{display: 'flex', flexDirection: 'column', gap: 12, opacity: shown}}>
          {CONFLICTS.map((c, i) => {
            const lt = t - rowAt(i);
            if (lt < 0) return null;
            return <ConflictRow key={c.pair} i={i} lt={lt} />;
          })}
        </div>
      </div>
    </BrowserFrame>
  );
};

/** ② 右侧：Lumina 的工具卡 */
export const ComposeChat: React.FC<{t: number}> = ({t}) => {
  const card = COMPOSE.at('card');
  const receipt = COMPOSE.at('receipt');
  return (
    <ToolChat
      t={t}
      say="这 4 个因子放一起有没有问题"
      tool="quant.rule.compose"
      args='{ "factors": ["roe","debt","pe", "grow"] }'
      cardAt={card.from}
      doneAt={receipt.from}
      receiptAt={receipt.from}
      receipt="3 处冲突 · 2 处要你拍板"
      sayAt={receipt.from + 24}
      replyText="冲突你裁完了，可以把规则写下来了。"
    />
  );
};

// ── ③ 造：策略卡 + 淘汰漏斗 + 回测（左边业务窗口） ────────────────────

const RuleRow: React.FC<{i: number; p: number}> = ({i, p}) => {
  const r = RULES[i];
  return (
    <div
      style={{
        display: 'flex',
        alignItems: 'center',
        gap: 14,
        height: 56,
        padding: '0 16px',
        borderRadius: 9,
        border: `1px solid ${p > 0.2 ? COLOR.accent : COLOR.border}`,
        background: p > 0.2 ? rgba(COLOR.accent, 0.08) : COLOR.panel,
        opacity: p,
        transform: `translateY(${Math.round((1 - p) * 8)}px)`,
      }}
    >
      <span style={{fontFamily: FONT.mono, fontSize: 18, color: COLOR.accent, width: 26}}>
        {r.no}
      </span>
      <span style={{fontSize: 19, color: COLOR.text, flex: 1, minWidth: 0}}>{r.rule}</span>
      <span style={{fontFamily: FONT.mono, fontSize: 19, color: COLOR.accentWarm, fontWeight: 700}}>
        {r.weight}%
      </span>
    </div>
  );
};

const Funnel: React.FC<{t: number}> = ({t}) => {
  const funnel = BUILD.at('funnel');
  const p = clamp01((t - funnel.from) / funnel.dur);
  const cur = Math.floor(p * FUNNEL.length);
  return (
    <div style={{display: 'flex', alignItems: 'flex-end', gap: 10, height: 96}}>
      {FUNNEL.map((v, i) => {
        const on = i <= cur;
        const w = 100 - i * 16;
        return (
          <div
            key={v}
            style={{
              width: 76,
              height: 96,
              display: 'flex',
              flexDirection: 'column',
              alignItems: 'center',
              justifyContent: 'flex-end',
              gap: 6,
            }}
          >
            <span
              style={{
                fontFamily: FONT.mono,
                fontSize: 18,
                fontWeight: 700,
                color: on ? COLOR.accent : COLOR.textFaint,
              }}
            >
              {on ? v : '—'}
            </span>
            <div
              style={{
                width: w,
                height: 12,
                borderRadius: 4,
                background: on ? COLOR.accent : COLOR.border,
                opacity: on ? 0.35 + (i / FUNNEL.length) * 0.6 : 0.3,
              }}
            />
          </div>
        );
      })}
    </div>
  );
};

const Backtest: React.FC<{t: number}> = ({t}) => {
  const bt = BUILD.at('backtest');
  const lt = t - bt.from;
  if (lt < 0) return null;
  const m1 = clamp01((lt - BACKTEST_INNER.at('m1').from) / BACKTEST_INNER.at('m1').dur);
  const m2 = clamp01((lt - BACKTEST_INNER.at('m2').from) / BACKTEST_INNER.at('m2').dur);
  const m3 = clamp01((lt - BACKTEST_INNER.at('m3').from) / BACKTEST_INNER.at('m3').dur);
  const curve = clamp01(
    (lt - BACKTEST_INNER.at('curve').from) / BACKTEST_INNER.at('curve').dur,
  );
  const items: {label: string; value: string; p: number}[] = [
    {label: '年化', value: BACKTEST.annual, p: m1},
    {label: '最大回撤', value: BACKTEST.drawdown, p: m2},
    {label: '胜率', value: BACKTEST.winRate, p: m3},
  ];
  // 净值曲线：一条平滑上行的折线（h 越高越靠上）
  const pts = [0.95, 0.88, 0.9, 0.78, 0.72, 0.6, 0.62, 0.48, 0.4, 0.3, 0.34, 0.22, 0.16, 0.1];
  const W = 300;
  const H = 56;
  const round = pts
    .map((v, i) => {
      const x = (i / (pts.length - 1)) * W;
      const y = v * H;
      return `${x.toFixed(1)},${y.toFixed(1)}`;
    })
    .join(' ');

  return (
    <div style={{display: 'flex', gap: 16}}>
      <div style={{display: 'flex', flexDirection: 'column', gap: 10, width: 210}}>
        {items.map((it) => (
          <div
            key={it.label}
            style={{
              display: 'flex',
              alignItems: 'baseline',
              gap: 10,
              opacity: it.p,
              transform: `translateY(${Math.round((1 - it.p) * 6)}px)`,
            }}
          >
            <span style={{fontSize: 16, color: COLOR.textDim, width: 82}}>{it.label}</span>
            <span style={{fontFamily: FONT.mono, fontSize: 22, fontWeight: 700, color: COLOR.accent}}>
              {it.value}
            </span>
          </div>
        ))}
        <div style={{fontSize: 15, color: COLOR.textFaint, opacity: curve}}>
          近 5 年 · {BACKTEST.benchmark}
        </div>
      </div>
      <div
        style={{
          flex: 1,
          borderRadius: 12,
          border: `1px solid ${COLOR.border}`,
          background: COLOR.panel,
          padding: '10px 14px',
          opacity: curve,
        }}
      >
        <svg width={W} height={H} viewBox={`0 0 ${W} ${H}`} style={{width: '100%', height: H}}>
          <polyline
            points={round}
            fill="none"
            stroke={COLOR.accent}
            strokeWidth={2.5}
            strokeLinejoin="round"
            pathLength={1}
            strokeDasharray={1}
            strokeDashoffset={1 - curve}
          />
        </svg>
      </div>
    </div>
  );
};

export const StrategyBench: React.FC<{t: number}> = ({t}) => {
  const rules = BUILD.at('rules');
  const backtest = BUILD.at('backtest');
  const per = rules.dur / RULES.length;
  const shown = clamp01((t - rules.from) / rules.dur);

  return (
    <BrowserFrame
      style={{width: '100%', height: '100%'}}
      tabTitle="策略卡"
      tabApp={QUANT_BRAND.tabApp}
      url="https://quant.example.com/strategy"
    >
      <div style={{flex: 1, padding: '18px 20px', overflow: 'hidden', display: 'flex', flexDirection: 'column', gap: 14}}>
        <div style={{display: 'flex', alignItems: 'center', gap: 12}}>
          <span style={{fontSize: 21, fontWeight: 700, color: COLOR.text}}>选股规则 · 4 条</span>
          <span style={{fontSize: 16, color: COLOR.textDim}}>权重由人定</span>
        </div>

        <div style={{display: 'flex', flexDirection: 'column', gap: 10}}>
          {RULES.map((_, i) => {
            const p = clamp01((t - rules.from - i * per) / per);
            if (p <= 0) return null;
            return <RuleRow key={i} i={i} p={p} />;
          })}
        </div>

        <Funnel t={t} />
        <Backtest t={t} />
        <div
          style={{
            marginTop: 'auto',
            fontSize: 16,
            color: COLOR.textFaint,
            opacity: clamp01((t - backtest.from) / backtest.dur),
          }}
        >
          从 5,200 只筛到 47 只 · 年化 18.7% · 最大回撤 21%
        </div>
      </div>
    </BrowserFrame>
  );
};

/** ③ 右侧：Lumina 的工具卡 */
export const BuildChat: React.FC<{t: number}> = ({t}) => {
  const card = BUILD.at('card');
  const receipt = BUILD.at('receipt');
  return (
    <ToolChat
      t={t}
      say="按裁完的结论，把策略写出来并回测"
      tool="quant.strategy.build"
      args='{ "rules": 4, "period": "5y" }'
      cardAt={card.from}
      doneAt={receipt.from}
      receiptAt={receipt.from}
      receipt="4 条规则 · 年化 18.7% · 回撤 21%"
      sayAt={receipt.from + 24}
      replyText="策略卡和回测都写好了，4 条规则的权重留着您复核。"
    />
  );
};

// ── 左/右面板（和 ToolSdk 共用同一套位置） ──────────────────────────────

const BIZ = {x: 70, y: 220, w: 760, h: 700};
const LUM = {x: 990, y: 220, w: 860, h: 700};

export const QuantPanels: React.FC<{
  step: 'lookup' | 'compose' | 'build';
  t: number;
  /** 谁在动，0 = 只看左边，1 = 只看右边，0.5 = 两边一样大 */
  focus: number;
}> = ({step, t, focus}) => {
  const Bench = step === 'lookup' ? FactorBench : step === 'compose' ? ConflictBench : StrategyBench;
  const Chat = step === 'lookup' ? LookupChat : step === 'compose' ? ComposeChat : BuildChat;

  const scL = 1 - 0.2 * Math.max(0, focus - 0.5);
  const scR = 1 - 0.2 * Math.max(0, 0.5 - focus);

  return (
    <>
      <div
        style={{
          position: 'absolute',
          inset: 0,
          transform: `scale(${scL})`,
          transformOrigin: `${BIZ.x + BIZ.w / 2}px ${BIZ.y + BIZ.h / 2}px`,
        }}
      >
        <div style={{position: 'absolute', left: BIZ.x, top: BIZ.y, width: BIZ.w, height: BIZ.h}}>
          <Bench t={t} />
        </div>
      </div>
      <div
        style={{
          position: 'absolute',
          inset: 0,
          transform: `scale(${scR})`,
          transformOrigin: `${LUM.x + LUM.w / 2}px ${LUM.y + LUM.h / 2}px`,
        }}
      >
        <LuminaFrame
          style={{position: 'absolute', left: LUM.x, top: LUM.y, width: LUM.w, height: LUM.h}}
        >
          <Chat t={t} />
        </LuminaFrame>
      </div>
    </>
  );
};
