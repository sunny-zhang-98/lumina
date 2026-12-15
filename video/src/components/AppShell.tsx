// 一张完整的产品界面。
//
// 消息列表在正中，其余模块各就各位嵌在界面上：模式在顶、导航在左、
// 流和上下文在右、裁决在底。整张图自始至终不动位置、不缩放。
//
// 变化只有一处：传进来的 focus 指向谁，谁就亮起来 ——
// 观众不用在画面里找，因为只有那一块在动。
//
// 颜色全部取自 theme.ts。

import React from 'react';
import {interpolate} from 'remotion';
import {COLOR, EASE, FONT} from '../theme';
import type {Msg, ShellState} from './shellActions';

export type Focus = 'mode' | 'flow' | 'msg' | 'nav' | 'stack' | 'policy' | null;

const MODES = ['只读', '审核编辑', '自动开发'];
const FLOW_STEPS = ['调查', '方案', '开发', '验证'];

const rgba = (hex: string, a: number) => {
  const n = parseInt(hex.slice(1), 16);
  return `rgba(${(n >> 16) & 255}, ${(n >> 8) & 255}, ${n & 255}, ${a})`;
};

const ease = (v: number) =>
  interpolate(Math.min(1, Math.max(0, v)), [0, 1], [0, 1], {easing: EASE.out});

/** 亮起来的区域：一圈内描边 + 一点点底色 */
const lit = (on: boolean, tone: string) => ({
  boxShadow: on ? `inset 0 0 0 1.5px ${rgba(tone, 0.7)}` : 'none',
  background: on ? rgba(tone, 0.05) : 'transparent',
});

const Bubble: React.FC<{m: Msg; time: number}> = ({m, time}) => {
  const a = m.born === undefined ? 1 : ease((time - m.born) / 14);
  const tool = m.tool;
  const tbl = tool?.born === undefined ? 1 : ease((time - tool.born) / 14);
  const user = m.role === 'user';

  return (
    <div
      style={{
        display: 'flex',
        flexDirection: 'column',
        alignItems: user ? 'flex-end' : 'flex-start',
        gap: 8,
        opacity: a,
        transform: `translateY(${Math.round((1 - a) * 10)}px)`,
      }}
    >
      <div
        style={{
          maxWidth: 780,
          padding: '14px 20px',
          borderRadius: 12,
          fontSize: 20,
          lineHeight: 1.65,
          color: COLOR.text,
          background: user ? rgba(COLOR.accentWarm, 0.12) : COLOR.bgSoft,
          border: `1px solid ${user ? rgba(COLOR.accentWarm, 0.35) : COLOR.border}`,
        }}
      >
        {m.text}
      </div>

      {tool ? (
        <div
          style={{
            width: 620,
            padding: '12px 16px',
            borderRadius: 10,
            background: COLOR.surface2,
            border: `1px solid ${
              tool.verdict ? rgba(COLOR.accentGreen, 0.45) : COLOR.border
            }`,
            opacity: tbl,
          }}
        >
          <div style={{display: 'flex', alignItems: 'center', gap: 10}}>
            <span
              style={{
                fontFamily: FONT.mono,
                fontSize: 15,
                color: COLOR.textDim,
              }}
            >
              {tool.name}
            </span>
            {tool.verdict ? (
              <span
                style={{
                  marginLeft: 'auto',
                  fontSize: 13,
                  color: COLOR.accentGreen,
                  border: `1px solid ${rgba(COLOR.accentGreen, 0.5)}`,
                  borderRadius: 5,
                  padding: '1px 8px',
                }}
              >
                {tool.verdict}
              </span>
            ) : null}
          </div>
          <div
            style={{
              marginTop: 6,
              fontFamily: FONT.mono,
              fontSize: 14,
              color: COLOR.textFaint,
            }}
          >
            {tool.args}
          </div>
        </div>
      ) : null}
    </div>
  );
};

export const AppShell: React.FC<{
  state: ShellState;
  time: number;
  focus: Focus;
}> = ({state, time, focus}) => {
  return (
    <div
      style={{
        width: 1920,
        height: 1080,
        display: 'flex',
        flexDirection: 'column',
        background: COLOR.bg,
        fontFamily: FONT.family,
        color: COLOR.text,
      }}
    >
      {/* ------------------------------------------------ 顶部：模式栏 */}
      <div
        style={{
          height: 64,
          flexShrink: 0,
          display: 'flex',
          alignItems: 'center',
          gap: 20,
          padding: '0 26px',
          borderBottom: `1px solid ${COLOR.border}`,
          ...lit(focus === 'mode', COLOR.accentPurple),
        }}
      >
        <span style={{fontSize: 20, fontWeight: 700, letterSpacing: 1}}>Lumina</span>
        <div style={{display: 'flex', gap: 8, marginLeft: 24}}>
          {MODES.map((m) => {
            const on = state.mode === m;
            return (
              <div
                key={m}
                style={{
                  padding: '7px 16px',
                  borderRadius: 8,
                  fontSize: 16,
                  color: on ? COLOR.accentPurple : COLOR.textFaint,
                  background: on ? rgba(COLOR.accentPurple, 0.14) : 'transparent',
                  border: `1px solid ${
                    on ? rgba(COLOR.accentPurple, 0.5) : 'transparent'
                  }`,
                }}
              >
                {m}
              </div>
            );
          })}
        </div>
        <span
          style={{
            marginLeft: 'auto',
            fontFamily: FONT.mono,
            fontSize: 13,
            color: COLOR.textFaint,
          }}
        >
          3 个工具 · 12 轮
        </span>
      </div>

      <div style={{flex: 1, display: 'flex', minHeight: 0}}>
        {/* ------------------------------------------------ 左：消息导航 */}
        <div
          style={{
            width: 240,
            flexShrink: 0,
            padding: '18px 14px',
            borderRight: `1px solid ${COLOR.border}`,
            display: 'flex',
            flexDirection: 'column',
            gap: 6,
            ...lit(focus === 'nav', COLOR.accent),
          }}
        >
          <div style={{fontSize: 12, letterSpacing: 1.2, color: COLOR.textFaint}}>
            消息导航
          </div>
          {Array.from({length: state.nav}).map((_, i) => (
            <div
              key={i}
              style={{
                display: 'flex',
                alignItems: 'center',
                gap: 8,
                height: 30,
                padding: '0 8px',
                borderRadius: 6,
                background: i === state.nav - 1 ? rgba(COLOR.accent, 0.12) : 'transparent',
              }}
            >
              <span
                style={{
                  width: 5,
                  height: 5,
                  borderRadius: 999,
                  background: i % 2 ? COLOR.accent : COLOR.accentWarm,
                }}
              />
              <span
                style={{
                  fontFamily: FONT.mono,
                  fontSize: 13,
                  color: COLOR.textDim,
                }}
              >
                {i % 2 ? `A${i}` : `U${i}`}
              </span>
            </div>
          ))}
        </div>

        {/* ------------------------------------------------ 中：消息列表 */}
        <div
          style={{
            flex: 1,
            minWidth: 0,
            padding: '26px 40px',
            display: 'flex',
            flexDirection: 'column',
            gap: 18,
            overflow: 'hidden',
            ...lit(focus === 'msg', COLOR.accentGreen),
          }}
        >
          {state.msgs.map((m) => (
            <Bubble key={m.id} m={m} time={time} />
          ))}
        </div>

        {/* ------------------------------------------------ 右：流 + 上下文栈 */}
        <div
          style={{
            width: 300,
            flexShrink: 0,
            display: 'flex',
            flexDirection: 'column',
            borderLeft: `1px solid ${COLOR.border}`,
          }}
        >
          <div
            style={{
              height: 300,
              flexShrink: 0,
              padding: 16,
              borderBottom: `1px solid ${COLOR.border}`,
              ...lit(focus === 'flow', COLOR.accent),
            }}
          >
            <div style={{fontSize: 12, letterSpacing: 1.2, color: COLOR.textFaint}}>
              流
            </div>
            <div style={{marginTop: 12, display: 'flex', flexDirection: 'column', gap: 4}}>
              {FLOW_STEPS.map((s, i) => {
                const on = i === state.flow;
                const done = i < state.flow;
                return (
                  <div
                    key={s}
                    style={{display: 'flex', alignItems: 'center', gap: 10, height: 34}}
                  >
                    <span
                      style={{
                        width: 8,
                        height: 8,
                        borderRadius: 999,
                        background: on
                          ? COLOR.accent
                          : done
                            ? rgba(COLOR.accent, 0.5)
                            : COLOR.border,
                      }}
                    />
                    <span
                      style={{
                        fontSize: 15,
                        color: on ? COLOR.text : COLOR.textFaint,
                      }}
                    >
                      {s}
                    </span>
                  </div>
                );
              })}
            </div>
          </div>

          <div
            style={{
              flex: 1,
              padding: 16,
              display: 'flex',
              flexDirection: 'column',
              gap: 8,
              ...lit(focus === 'stack', COLOR.accentGreen),
            }}
          >
            <div style={{fontSize: 12, letterSpacing: 1.2, color: COLOR.textFaint}}>
              上下文
            </div>
            {state.blocks.map((b, i) => (
              <div
                key={`${b}-${i}`}
                style={{
                  padding: '10px 12px',
                  borderRadius: 8,
                  fontSize: 13,
                  color: COLOR.textDim,
                  background: COLOR.bgSoft,
                  border: `1px solid ${COLOR.border}`,
                  borderLeft: `2px solid ${rgba(COLOR.accentGreen, 0.6)}`,
                }}
              >
                {b}
              </div>
            ))}
          </div>
        </div>
      </div>

      {/* ------------------------------------------------ 底部：裁决条 */}
      <div
        style={{
          height: 100,
          flexShrink: 0,
          display: 'flex',
          alignItems: 'center',
          gap: 16,
          padding: '0 26px',
          borderTop: `1px solid ${COLOR.border}`,
          ...lit(focus === 'policy', COLOR.accentRed),
        }}
      >
        <span style={{fontSize: 13, letterSpacing: 1.2, color: COLOR.textFaint}}>
          策略
        </span>
        {state.verdict ? (
          <span style={{fontFamily: FONT.mono, fontSize: 17, color: COLOR.textDim}}>
            fs.run_command → danger ✓ → 黑名单 ✓ →{' '}
            <span style={{color: COLOR.accentGreen, fontWeight: 600}}>
              {state.verdict}
            </span>
          </span>
        ) : (
          <span style={{fontFamily: FONT.mono, fontSize: 17, color: COLOR.textFaint}}>
            等待调用
          </span>
        )}
      </div>
    </div>
  );
};
