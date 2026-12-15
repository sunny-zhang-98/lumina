// 一张图：把镜头的两条曲线和它们的速度画出来。
//
// 只看两件事——
//   ① 位置曲线本身是不是顺的
//   ② 速度曲线在两端是不是收在 0（收不到就会一顿）
//
// 三段全用 TravelDemo 里那份参数，改那边这里跟着变。

import React from 'react';
import {AbsoluteFill, Easing, useCurrentFrame} from 'remotion';
import {COLOR, FONT} from '../theme';
import {HOLD_FRAMES} from '../timing';

const DUR = 96;
/** 一拍里动作占的比例，剩下的是统一停顿 —— 和 TravelDemo 完全一致 */
const MOVE = (DUR - HOLD_FRAMES) / DUR;
const NEAR = 0.9;
const FAR = 0.52;

/** 唯一一条曲线，和 TravelDemo 里那根一模一样 */
const CURVE = Easing.bezier(0.38, 0, 0.18, 1);

type Sample = {p: number; s: number; k: number};

const SAMPLES: Sample[] = Array.from({length: DUR}, (_, i) => {
  const p = i / (DUR - 1);
  const q = CURVE(Math.min(1, p / MOVE));
  return {
    p,
    // 钟形是 q 的副产物：峰值必在 q=0.5，也就是平移正中
    s: NEAR + (FAR - NEAR) * 4 * q * (1 - q),
    k: q,
  };
});

/** 差分出速度：一帧走了多少 */
const speed = (pick: (s: Sample) => number) =>
  SAMPLES.map((s, i) => {
    if (i === 0) return pick(SAMPLES[1]) - pick(SAMPLES[0]);
    return pick(s) - pick(SAMPLES[i - 1]);
  });

const dS = speed((s) => s.s);
const dK = speed((s) => s.k);

export const CURVE_LAB_FRAMES = DUR * 3;

const PAD_L = 90;
const PAD_R = 40;
const PLOT_W = 1920 - PAD_L - PAD_R;

const Plot: React.FC<{
  title: string;
  sub: string;
  /** 每条线：颜色 + 采样值 */
  lines: {color: string; values: number[]; label: string}[];
  /** 纵轴范围 */
  min: number;
  max: number;
  /** 竖线标记（0..1 的进度） */
  marks?: {at: number; color: string}[];
  /** 横轴范围：真值 or 速度 */
  width: number;
  /** 图高 */
  h?: number;
}> = ({title, sub, lines, min, max, marks, width, h = 170}) => {
  const H = h;
  const yOf = (v: number) => H - ((v - min) / (max - min)) * (H - 20) - 10;
  const xOf = (i: number) => (i / (DUR - 1)) * width;

  return (
    <div style={{display: 'flex', flexDirection: 'column', gap: 6}}>
      <div style={{display: 'flex', alignItems: 'baseline', gap: 14}}>
        <span style={{fontSize: 26, fontWeight: 600, color: COLOR.text}}>{title}</span>
        <span style={{fontSize: 18, color: COLOR.textFaint}}>{sub}</span>
      </div>

      <svg width={PLOT_W} height={H} style={{overflow: 'visible'}}>
        {/* 零线 / 网格 */}
        {[0, 0.25, 0.5, 0.75, 1].map((g) => (
          <line
            key={g}
            x1={0}
            y1={yOf(min + (max - min) * g)}
            x2={width}
            y2={yOf(min + (max - min) * g)}
            stroke={COLOR.border}
            strokeWidth={1}
            strokeDasharray="3 6"
          />
        ))}

        {/* 竖直标记 */}
        {(marks ?? []).map((m, i) => (
          <line
            key={i}
            x1={xOf(m.at * (DUR - 1))}
            y1={0}
            x2={xOf(m.at * (DUR - 1))}
            y2={H}
            stroke={m.color}
            strokeWidth={1.5}
            strokeDasharray="4 5"
          />
        ))}

        {/* 曲线 */}
        {lines.map((l) => (
          <polyline
            key={l.label}
            points={l.values.map((v, i) => `${xOf(i)},${yOf(v)}`).join(' ')}
            fill="none"
            stroke={l.color}
            strokeWidth={3}
            strokeLinejoin="round"
          />
        ))}
      </svg>

      <div style={{display: 'flex', gap: 26, fontSize: 17, color: COLOR.textDim}}>
        {lines.map((l) => (
          <span key={l.label} style={{color: l.color}}>
            ● {l.label}
          </span>
        ))}
      </div>
    </div>
  );
};

export const CurveLab: React.FC = () => {
  const t = useCurrentFrame();

  // 这一帧的读数，跟着走
  const idx = t % DUR;
  const cur = SAMPLES[idx];
  const vs = dS[idx];
  const vk = dK[idx] * 100;

  return (
    <AbsoluteFill
      style={{
        backgroundColor: COLOR.bg,
        fontFamily: FONT.family,
        color: COLOR.text,
        padding: '46px 40px 40px 90px',
        flexDirection: 'column',
        gap: 26,
      }}
    >
      <div style={{display: 'flex', alignItems: 'baseline', gap: 24}}>
        <span style={{fontSize: 36, fontWeight: 700}}>镜头曲线</span>
        <span style={{fontSize: 20, color: COLOR.textFaint, fontFamily: FONT.mono}}>
          q = bezier(.55,.08,.35,1)　k = q　s = NEAR + (FAR−NEAR)·4q(1−q)
        </span>
        <span
          style={{
            marginLeft: 'auto',
            fontFamily: FONT.mono,
            fontSize: 20,
            color: COLOR.textDim,
          }}
        >
          frame {idx} / {DUR - 1}　s={cur.s.toFixed(3)}　k={cur.k.toFixed(3)}　
          ds={vs.toFixed(4)}　dk={vk.toFixed(2)}
        </span>
      </div>

      <Plot
        title="缩放 s"
        sub="1 = 贴住一块，0.4 = 拉远；峰值必在正中间"
        lines={[{color: COLOR.accentGreen, values: SAMPLES.map((x) => x.s), label: 's'}]}
        min={FAR}
        max={NEAR}
        marks={[{at: 0.5, color: COLOR.accentGreen}]}
        width={PLOT_W}
      />

      <Plot
        title="平移进度 k"
        sub="0 不动，1 到位；整拍只有这一条曲线"
        lines={[{color: COLOR.accent, values: SAMPLES.map((x) => x.k), label: 'k'}]}
        min={0}
        max={1}
        marks={[{at: 0.5, color: COLOR.accent}]}
        width={PLOT_W}
      />

      <Plot
        title="平移速度 dk/df"
        sub="两端收到 0 —— 收不到就会在交接处一顿"
        lines={[{color: COLOR.accent, values: dK, label: 'dk/df'}]}
        min={Math.min(...dK, 0) * 1.15}
        max={Math.max(...dK, 0.0001) * 1.15}
        marks={[{at: 0.5, color: COLOR.accent}]}
        width={PLOT_W}
        h={150}
      />

      <Plot
        title="缩放速度 ds/df"
        sub="负值是拉远，升温是推近；同样要收到 0"
        lines={[{color: COLOR.accentGreen, values: dS, label: 'ds/df'}]}
        min={Math.min(...dS, 0) * 1.15}
        max={Math.max(...dS, 0.0001) * 1.15}
        marks={[{at: 0.5, color: COLOR.accentGreen}]}
        width={PLOT_W}
        h={150}
      />

      <div style={{display: 'flex', gap: 40, fontSize: 19, color: COLOR.textFaint}}>
        <span>首帧 ds = {dS[0].toFixed(5)}，末帧 ds = {dS[DUR - 1].toFixed(5)}</span>
        <span>首帧 dk = {dK[0].toFixed(5)}，末帧 dk = {dK[DUR - 1].toFixed(5)}</span>
      </div>
    </AbsoluteFill>
  );
};
