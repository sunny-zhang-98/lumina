// 工具策略总览：一个模式下的全部工具，每个工具挂了哪些策略、是否自动执行。
//
// 对应 DESIGN.md：
//   「我们定义了一个模式作为一个工具集」
//   「每个模式的每个工具都可以配置 三种策略」
//
// 这张表是「配置结果」，Pipeline 是「一次调用怎么过」，Editor 是「某条策略长什么样」。
// 组件只认 (board, time, focus)：逐行进场、鼠标扫到哪行，全按帧算。
//
// 颜色全部取自 theme.ts。

import React from 'react';
import {interpolate} from 'remotion';
import {COLOR, EASE, FONT} from '../theme';
import {KIND_COLOR} from './policyKinds';
import type {PolicyKind} from './policyKinds';
import type {Board, ToolCard} from './policyState';

const WIDTH = 1600;
const ROW_H = 82;

const clamp01 = (v: number) => Math.min(1, Math.max(0, v));
const ease = (v: number) =>
  interpolate(clamp01(v), [0, 1], [0, 1], {easing: EASE.out});

const rgba = (hex: string, a: number) => {
  const n = parseInt(hex.slice(1), 16);
  return `rgba(${(n >> 16) & 255}, ${(n >> 8) & 255}, ${n & 255}, ${a})`;
};

/** 一条策略的小标签 */
const Chip: React.FC<{name: string; kind: PolicyKind}> = ({name, kind}) => {
  const c = KIND_COLOR[kind];
  return (
    <span
      style={{
        fontFamily: FONT.mono,
        fontSize: 13,
        lineHeight: 1,
        color: c,
        background: rgba(c, 0.1),
        border: `1px solid ${rgba(c, 0.45)}`,
        borderRadius: 6,
        padding: '5px 9px',
        whiteSpace: 'nowrap',
      }}
    >
      {name}
    </span>
  );
};

/** 小号 auto_run 开关 */
const MiniSwitch: React.FC<{on: boolean}> = ({on}) => {
  const W = 46;
  const H = 22;
  const K = 16;
  const c = on ? COLOR.accentWarm : COLOR.textFaint;
  return (
    <div
      style={{
        position: 'relative',
        width: W,
        height: H,
        flexShrink: 0,
        borderRadius: H / 2,
        boxSizing: 'border-box',
        background: on ? rgba(COLOR.accentWarm, 0.16) : COLOR.switchOff,
        border: `1.5px solid ${rgba(c, on ? 0.7 : 0.4)}`,
      }}
    >
      <div
        style={{
          position: 'absolute',
          top: 2,
          left: on ? W - K - 4 : 2,
          width: K,
          height: K,
          borderRadius: '50%',
          background: c,
        }}
      />
    </div>
  );
};

/** 一个工具一行 */
const ToolRow: React.FC<{
  tool: ToolCard;
  time: number;
  /** 这一行开始进场的帧 */
  at: number;
  focused: boolean;
}> = ({tool, time, at, focused}) => {
  const p = ease((time - at) / 14);
  const empty = tool.blacklist.length === 0 && tool.whitelist.length === 0;

  return (
    <div
      style={{
        display: 'flex',
        alignItems: 'center',
        gap: 20,
        height: ROW_H,
        padding: '0 20px',
        boxSizing: 'border-box',
        borderRadius: 12,
        background: focused ? rgba(COLOR.accent, 0.07) : COLOR.bgSoft,
        border: `1.5px solid ${focused ? rgba(COLOR.accent, 0.55) : COLOR.border}`,
        opacity: p,
        transform: `translateY(${Math.round((1 - p) * 8)}px)`,
      }}
    >
      {/* 名字 + 说明 */}
      <div style={{width: 380, flexShrink: 0, minWidth: 0}}>
        <div
          style={{
            fontFamily: FONT.mono,
            fontSize: 18,
            color: focused ? COLOR.text : COLOR.textDim,
            whiteSpace: 'nowrap',
            overflow: 'hidden',
            textOverflow: 'ellipsis',
          }}
        >
          {tool.tool}
        </div>
        <div style={{fontSize: 13, color: COLOR.textFaint, marginTop: 5}}>
          {tool.desc}
        </div>
      </div>

      {/* auto_run */}
      <div
        style={{
          width: 156,
          flexShrink: 0,
          display: 'flex',
          alignItems: 'center',
          gap: 9,
        }}
      >
        <MiniSwitch on={tool.autoRun} />
        <span
          style={{
            fontSize: 13,
            color: tool.autoRun ? COLOR.accentWarm : COLOR.textFaint,
          }}
        >
          {tool.autoRun ? '自动执行' : '人工确认'}
        </span>
      </div>

      {/* 绑定的策略 */}
      <div
        style={{
          flex: 1,
          minWidth: 0,
          display: 'flex',
          alignItems: 'center',
          gap: 8,
          flexWrap: 'wrap',
        }}
      >
        {empty ? (
          <span style={{fontSize: 13, color: COLOR.textFaint}}>
            没有挂策略 · 一律转人工确认
          </span>
        ) : (
          <>
            <span style={{fontSize: 12, color: COLOR.textFaint, marginRight: 2}}>
              黑
            </span>
            {tool.blacklist.map((n) => (
              <Chip key={`b-${n}`} name={n} kind="blacklist" />
            ))}
            {tool.blacklist.length === 0 ? (
              <span style={{fontSize: 12, color: COLOR.textFaint}}>—</span>
            ) : null}
            <span style={{fontSize: 12, color: COLOR.textFaint, marginLeft: 6}}>
              白
            </span>
            {tool.whitelist.map((n) => (
              <Chip key={`w-${n}`} name={n} kind="whitelist" />
            ))}
            {tool.whitelist.length === 0 ? (
              <span style={{fontSize: 12, color: COLOR.textFaint}}>—</span>
            ) : null}
          </>
        )}
      </div>
    </div>
  );
};

export const PolicyBoard: React.FC<{
  board: Board;
  time: number;
  /** 鼠标正扫到哪个工具 */
  focus?: string;
  /** 这块画面从第几帧开始进场 */
  inAt?: number;
}> = ({board, time, focus, inAt = 0}) => {
  const inP = ease((time - inAt) / 16);
  const rules =
    board.danger.length +
    board.tools.reduce((n, t) => n + t.blacklist.length + t.whitelist.length, 0);
  const dangerIn = ease((time - inAt - 8) / 14);

  return (
    <div
      style={{
        width: WIDTH,
        display: 'flex',
        flexDirection: 'column',
        background: COLOR.bgSoft,
        border: `1.5px solid ${COLOR.border}`,
        borderRadius: 18,
        padding: '24px 30px 26px',
        boxSizing: 'border-box',
        gap: 18,
        opacity: inP,
        transform: `translateY(${Math.round((1 - inP) * 12)}px)`,
      }}
    >
      {/* 头部 */}
      <div style={{display: 'flex', alignItems: 'baseline', gap: 12}}>
        <span style={{fontSize: 24, fontWeight: 700, color: COLOR.text}}>
          工具策略
        </span>
        <span
          style={{fontSize: 20, color: COLOR.textDim, fontFamily: FONT.mono}}
        >
          · {board.mode}
        </span>
        <div style={{flex: 1}} />
        <span style={{fontSize: 13, color: COLOR.textFaint}}>
          {board.tools.length} 个工具 · {rules} 条策略
        </span>
      </div>

      {/* 全局危险检测 */}
      <div
        style={{
          display: 'flex',
          alignItems: 'center',
          gap: 14,
          padding: '14px 20px',
          borderRadius: 12,
          background: rgba(COLOR.accentRed, 0.06),
          border: `1.5px solid ${rgba(COLOR.accentRed, 0.32)}`,
          opacity: dangerIn,
        }}
      >
        <span style={{fontSize: 16, fontWeight: 700, color: COLOR.accentRed}}>
          ⚠ 危险检测
        </span>
        <span style={{fontSize: 13, color: COLOR.textFaint}}>
          全局 · 每个调用都过，不参与工具绑定
        </span>
        <div style={{flex: 1}} />
        {board.danger.map((n) => (
          <Chip key={n} name={n} kind="danger" />
        ))}
      </div>

      {/* 表头 */}
      <div
        style={{
          display: 'flex',
          alignItems: 'center',
          gap: 20,
          padding: '0 20px',
          fontSize: 12,
          letterSpacing: 1.5,
          color: COLOR.textFaint,
          opacity: dangerIn,
        }}
      >
        <span style={{width: 380, flexShrink: 0}}>工具</span>
        <span style={{width: 156, flexShrink: 0, fontFamily: FONT.mono}}>
          auto_run
        </span>
        <span style={{flex: 1}}>绑定的策略（顺序即执行顺序）</span>
      </div>

      {/* 工具表 */}
      <div style={{display: 'flex', flexDirection: 'column', gap: 10}}>
        {board.tools.map((t, i) => (
          <ToolRow
            key={t.tool}
            tool={t}
            time={time}
            at={inAt + 14 + i * 4}
            focused={focus === t.tool}
          />
        ))}
      </div>
    </div>
  );
};
