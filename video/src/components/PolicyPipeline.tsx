// 裁决流水线：一次工具调用进来，两条支路并行跑，最后合并。
//
// 对应 src/agent/policy.rs::evaluate：
//   ① danger 全局，按 tool 匹配，任一 risky 记原因（内部 break，不阻断）
//   ② auto_run ? 黑名单（全票 pass）: 白名单（任一 pass）
//   ③ 合并：deny 直接拒；danger 命中则把 execute / ask 升级成危险询问
//
// 组件只认 (run, time)：走到第几步、哪条被短路，全按 steps 里的 at 推算。

import React from 'react';
import {interpolate} from 'remotion';
import {COLOR, EASE, FONT} from '../theme';
import type {PolicyLine, PolicyRun, TraceStep} from './policyState';

type ForkStep = Extract<TraceStep, {kind: 'fork'}>;
type MergeStep = Extract<TraceStep, {kind: 'merge'}>;

const FADE = 14;
const ROW_H = 72;
/** 一条策略「执行中」占的帧数 */
const RUN_FRAMES = 14;

const VERDICT_COLOR: Record<string, string> = {
  safe: COLOR.accentGreen,
  risky: COLOR.accentRed,
  pass: COLOR.accentGreen,
  ask: COLOR.accentWarm,
  deny: COLOR.accentRed,
};

const DECISION_TEXT: Record<string, string> = {
  execute: '执行',
  ask: '询问',
  deny: '拒绝',
};

const DECISION_COLOR: Record<string, string> = {
  execute: COLOR.accentGreen,
  ask: COLOR.accentWarm,
  deny: COLOR.accentRed,
};

type LineState = 'pending' | 'running' | 'done' | 'skipped';

const clamp01 = (v: number) => Math.min(1, Math.max(0, v));
const ease = (v: number) =>
  interpolate(clamp01(v), [0, 1], [0, 1], {easing: EASE.out});

const rgba = (hex: string, a: number) => {
  const n = parseInt(hex.slice(1), 16);
  return `rgba(${(n >> 16) & 255}, ${(n >> 8) & 255}, ${n & 255}, ${a})`;
};

/** 一条策略行的状态：没到 / 正在跑 / 出了结论 / 被前面短路跳过 */
const stateOf = (
  run: PolicyRun,
  line: PolicyLine,
  list: PolicyLine[],
  time: number,
): LineState => {
  const step = run.steps.find(
    (s) => (s.kind === 'danger' || s.kind === 'chain') && s.policy === line.policy,
  );

  const idx = list.findIndex((l) => l.policy === line.policy);
  const cutBefore = list.slice(0, idx).some((l) => {
    const s = run.steps.find(
      (x) => (x.kind === 'danger' || x.kind === 'chain') && x.policy === l.policy,
    );
    if (!s || s.at > time) return false;
    return (s.kind === 'danger' && s.stop) || (s.kind === 'chain' && s.stops);
  });

  if (!step) return cutBefore ? 'skipped' : 'pending';
  if (time < step.at) return 'pending';

  // 每条策略只「跑」这么几帧，之后就把结论亮出来
  return time < step.at + RUN_FRAMES ? 'running' : 'done';
};

/** 一行策略 */
const PolicyRow: React.FC<{
  run: PolicyRun;
  line: PolicyLine;
  list: PolicyLine[];
  time: number;
  order: number;
}> = ({run, line, list, time, order}) => {
  const st = stateOf(run, line, list, time);
  const step = run.steps.find(
    (s) => (s.kind === 'danger' || s.kind === 'chain') && s.policy === line.policy,
  );
  const verdict = step && 'verdict' in step ? step.verdict : undefined;

  const vColor = verdict ? VERDICT_COLOR[verdict] : COLOR.textFaint;

  return (
    <div
      style={{
        display: 'flex',
        alignItems: 'center',
        gap: 14,
        height: ROW_H,
        opacity: st === 'skipped' ? 0.45 : st === 'pending' ? 0.5 : 1,
        transform: `translateX(${st === 'running' ? 4 : 0}px)`,
      }}
    >
      <span
        style={{
          width: 22,
          flexShrink: 0,
          fontFamily: FONT.mono,
          fontSize: 13,
          color: st === 'done' ? vColor : COLOR.textFaint,
          textAlign: 'center',
        }}
      >
        {st === 'skipped' ? '–' : order}
      </span>

      <div style={{flex: 1, minWidth: 0}}>
        <div
          style={{
            fontFamily: FONT.mono,
            fontSize: 17,
            color: COLOR.text,
            whiteSpace: 'nowrap',
            overflow: 'hidden',
            textOverflow: 'ellipsis',
          }}
        >
          {line.policy}
        </div>
        <div
          style={{
            fontFamily: FONT.mono,
            fontSize: 12.5,
            color: COLOR.textFaint,
            marginTop: 3,
            whiteSpace: 'nowrap',
            overflow: 'hidden',
            textOverflow: 'ellipsis',
          }}
        >
          {line.snippet}
        </div>
      </div>

      <span
        style={{
          flexShrink: 0,
          fontFamily: FONT.mono,
          fontSize: 14,
          color: st === 'running' ? COLOR.textDim : vColor,
          border: `1px solid ${rgba(st === 'running' ? COLOR.textFaint : vColor, 0.5)}`,
          background: st === 'done' ? rgba(vColor, 0.12) : 'transparent',
          borderRadius: 6,
          padding: '3px 10px',
          opacity: st === 'pending' ? 0.3 : 1,
          minWidth: 76,
          textAlign: 'center',
        }}
      >
        {st === 'running' ? '···' : st === 'skipped' ? '跳过' : verdict ?? ''}
      </span>
    </div>
  );
};

/** auto_run 开关：圆钮从关滑到开 */
const ToggleSwitch: React.FC<{on: boolean; p: number}> = ({on, p}) => {
  const W = 66;
  const H = 32;
  const K = 24;
  const color = on ? COLOR.accentWarm : COLOR.textFaint;
  const x = 3 + p * (W - K - 6);

  return (
    <div
      style={{
        position: 'relative',
        width: W,
        height: H,
        flexShrink: 0,
        borderRadius: H / 2,
        boxSizing: 'border-box',
        background: on ? rgba(COLOR.accentWarm, 0.18) : COLOR.switchOff,
        border: `1.5px solid ${rgba(color, on ? 0.75 : 0.45)}`,
      }}
    >
      <div
        style={{
          position: 'absolute',
          top: 3,
          left: x,
          width: K,
          height: K,
          borderRadius: '50%',
          background: color,
        }}
      />
    </div>
  );
};

export const PolicyPipeline: React.FC<{
  run: PolicyRun;
  time: number;
}> = ({run, time}) => {
  const {call} = run;
  const inP = ease((time - run.at) / FADE);
  // 开关跟着这次 run 拨过去
  const switchP = call.autoRun ? ease((time - run.at) / 18) : 0;
  const sideLabel = run.side === 'blacklist' ? '黑名单' : '白名单';
  const sideRule = run.side === 'blacklist' ? '全票 pass 才放行' : '任一 pass 就放行';
  const sideColor = run.side === 'blacklist' ? COLOR.accentWarm : COLOR.accentGreen;

  const fork = run.steps.find((s): s is ForkStep => s.kind === 'fork');
  const forkDone = fork ? time >= fork.at : false;

  const merge = run.steps.find((s): s is MergeStep => s.kind === 'merge');
  const mergeDone = merge ? time >= merge.at : false;
  const mergeColor = !merge || !mergeDone
    ? COLOR.textFaint
    : merge.danger && merge.decision === 'ask'
      ? COLOR.accentRed
      : DECISION_COLOR[merge.decision];

  return (
    <div
      style={{
        width: '100%',
        opacity: inP,
        display: 'flex',
        flexDirection: 'column',
        gap: 14,
        // 面板自己的底：三张子卡之间有 14px 缝，
        // 没有这层底，缝里是透明的 —— 下面的消息会直接透上来
        background: COLOR.bgSoft,
        border: `1.5px solid ${COLOR.border}`,
        borderRadius: 16,
        padding: 22,
        boxSizing: 'border-box',
      }}
    >
      {/* 调用进来 */}
      <div
        style={{
          display: 'flex',
          alignItems: 'center',
          gap: 18,
          padding: '20px 28px',
          background: COLOR.panel,
          border: `1.5px solid ${COLOR.border}`,
          borderRadius: 16,
        }}
      >
        <span
          style={{
            fontFamily: FONT.mono,
            fontSize: 19,
            color: COLOR.accent,
            flexShrink: 0,
          }}
        >
          {call.tool}
        </span>
        <span
          style={{
            fontFamily: FONT.mono,
            fontSize: 19,
            color: COLOR.text,
            whiteSpace: 'nowrap',
            overflow: 'hidden',
            textOverflow: 'ellipsis',
          }}
        >
          {call.args}
        </span>
        <div style={{flex: 1}} />
        <span
          style={{
            fontFamily: FONT.mono,
            fontSize: 13,
            color: COLOR.textFaint,
            flexShrink: 0,
          }}
        >
          auto_run
        </span>
        <ToggleSwitch on={call.autoRun} p={switchP} />
        <span
          style={{
            fontFamily: FONT.mono,
            fontSize: 15,
            width: 44,
            flexShrink: 0,
            color: call.autoRun ? COLOR.accentWarm : COLOR.textFaint,
          }}
        >
          {String(call.autoRun)}
        </span>
      </div>

      {/* 分叉 */}
      <div
        style={{
          textAlign: 'center',
          fontFamily: FONT.mono,
          fontSize: 12.5,
          letterSpacing: 2,
          color: COLOR.textFaint,
          opacity: forkDone ? 1 : 0.25,
        }}
      >
        ▼ 两条支路并行，最后合并 ▼
      </div>

      {/* 两支路 */}
      <div style={{display: 'flex', gap: 44, alignItems: 'flex-start'}}>
        {/* ① danger */}
        <div
          style={{
            flex: 1,
            minWidth: 0,
            padding: '16px 22px 10px',
            borderRadius: 14,
            background: COLOR.bgSoft,
            border: `1.5px solid ${rgba(COLOR.accentRed, 0.35)}`,
          }}
        >
          <div style={{display: 'flex', alignItems: 'baseline', gap: 10}}>
            <span style={{fontSize: 19, fontWeight: 700, color: COLOR.accentRed}}>
              ① 危险检测
            </span>
            <span style={{fontSize: 13, color: COLOR.textFaint}}>
              全局 · 不参与工具绑定
            </span>
          </div>
          <div style={{marginTop: 6}}>
            {run.danger.map((l, i) => (
              <PolicyRow
                key={l.policy}
                run={run}
                line={l}
                list={run.danger}
                time={time}
                order={i + 1}
              />
            ))}
          </div>
        </div>

        {/* ② 黑 / 白名单 */}
        <div
          style={{
            flex: 1,
            minWidth: 0,
            padding: '16px 22px 10px',
            borderRadius: 14,
            background: COLOR.bgSoft,
            border: `1.5px solid ${rgba(sideColor, 0.35)}`,
          }}
        >
          <div style={{display: 'flex', alignItems: 'baseline', gap: 10}}>
            <span style={{fontSize: 19, fontWeight: 700, color: sideColor}}>
              ② {sideLabel}
            </span>
            <span style={{fontSize: 13, color: COLOR.textFaint}}>
              {sideRule}
            </span>
          </div>
          <div style={{marginTop: 6}}>
            {run.chain.map((l, i) => (
              <PolicyRow
                key={l.policy}
                run={run}
                line={l}
                list={run.chain}
                time={time}
                order={i + 1}
              />
            ))}
          </div>
        </div>
      </div>

      {/* 合并 */}
      <div
        style={{
          display: 'flex',
          alignItems: 'center',
          gap: 18,
          padding: '18px 28px',
          minHeight: 92,
          borderRadius: 14,
          background: mergeDone ? rgba(mergeColor, 0.08) : COLOR.bgSoft,
          border: `1.5px solid ${mergeDone ? rgba(mergeColor, 0.5) : COLOR.border}`,
        }}
      >
        <span
          style={{
            fontFamily: FONT.mono,
            fontSize: 13,
            letterSpacing: 1.5,
            color: COLOR.textFaint,
            flexShrink: 0,
          }}
        >
          ③ 合并
        </span>
        <span
          style={{
            fontSize: 17,
            color: mergeDone ? COLOR.text : COLOR.textFaint,
            opacity: mergeDone ? 1 : 0.5,
            whiteSpace: 'nowrap',
            overflow: 'hidden',
            textOverflow: 'ellipsis',
          }}
        >
          {merge && mergeDone ? merge.reason ?? '' : '等两条支路跑完'}
        </span>
        <div style={{flex: 1}} />
        <span
          style={{
            flexShrink: 0,
            fontFamily: FONT.mono,
            fontSize: 17,
            letterSpacing: 1,
            color: mergeColor,
            border: `1px solid ${rgba(mergeColor, 0.55)}`,
            background: mergeDone ? rgba(mergeColor, 0.14) : 'transparent',
            borderRadius: 8,
            padding: '6px 16px',
            opacity: mergeDone ? 1 : 0.35,
          }}
        >
          {merge && mergeDone ? DECISION_TEXT[merge.decision] : '待定'}
        </span>
      </div>
    </div>
  );
};
