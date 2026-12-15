// 业务系统接入 AI —— 画面。
//
// 世界坐标里摆着三块业务窗口和一张工具卡，镜头在它上面飞：
// 全景看「三个系统共用同一套注册」，推近看「值怎么落进表单」。
//
// 屏幕全部由 bridgeActions.APPS 的数据画出来，这里不认识任何一个具体系统；
// 换 OA / ERP / CRM 只是换数据，组件不动。

import React from 'react';
import {interpolate} from 'remotion';
import {COLOR, EASE, FONT} from '../theme';
import {APPS, appOf, type BridgeState} from './bridgeActions';
import {BridgeWindow} from './BridgeWindow';
import type {Cam} from './camera';

const W = 1780;
const H = 660;

/** 世界：三块业务窗口横排，工具卡摆在它们下方 */
const WIN_W = 760;
const WIN_H = 620;
const GAP_X = 980;
const TW = 420;
const CARD_X = 1300;
const CARD_Y = 760;
const WORLD_W = 2900;
const WORLD_H = 1400;

/** 每个字段「落值」花多少帧 */
const PER = 16;

const clamp01 = (v: number) => Math.min(1, Math.max(0, v));
const ease = (v: number) =>
  interpolate(clamp01(v), [0, 1], [0, 1], {easing: EASE.out});

const rgba = (hex: string, a: number) => {
  const n = parseInt(hex.slice(1), 16);
  return `rgba(${(n >> 16) & 255}, ${(n >> 8) & 255}, ${n & 255}, ${a})`;
};

const ACCENT: Record<string, string> = {
  green: COLOR.accentGreen,
  blue: COLOR.accent,
  warm: COLOR.accentWarm,
};

export const FrontendBridge: React.FC<{
  state: BridgeState;
  time: number;
  /** 镜头：帧 → 「看世界哪里、放大多少」 */
  camera: (t: number) => Cam;
}> = ({state, time, camera}) => {
  const app = appOf(state.app);
  const accent = ACCENT[app.accent] ?? COLOR.accent;
  const n = app.fields.length;

  // 填到第几个字段：reducer 只记 callAt，进度由 time 算
  const filled =
    state.callAt === undefined
      ? 0
      : Math.max(0, Math.min(n, Math.floor((time - state.callAt) / PER)));
  const filling = state.callAt !== undefined && state.review === undefined;

  const reviewIn = state.review ? ease((time - state.at) / 12) : 0;

  // 镜头：世界坐标 → 一层 transform，关键帧由场景给
  const cam = camera(time);

  return (
    <div style={{position: 'relative', width: W, height: H, overflow: 'hidden'}}>
      {/* ---------------- 世界：镜头在它上面飞 ---------------- */}
      <div
        style={{
          position: 'absolute',
          left: 0,
          top: 0,
          transformOrigin: '0 0',
          transform: `scale(${cam.s}) translate(${-Math.round(cam.x)}px, ${-Math.round(cam.y)}px)`,
        }}
      >
        <svg
          width={WORLD_W}
          height={WORLD_H}
          style={{position: 'absolute', left: 0, top: 0, pointerEvents: 'none'}}
        >
          {APPS.map((it, i) => {
            const on = it.key === state.app;
            const c = ACCENT[it.accent] ?? COLOR.accent;
            const x0 = i * GAP_X + WIN_W - 6;
            const d = `M ${x0} 300 C ${x0 + 220} 300 ${CARD_X - 260} ${CARD_Y + 120} ${CARD_X} ${CARD_Y + 120}`;
            return (
              <g key={it.key} opacity={on ? 1 : 0.16}>
                <path
                  d={d}
                  fill="none"
                  stroke={rgba(c, 0.45)}
                  strokeWidth={2}
                  strokeDasharray="4 10"
                  strokeDashoffset={-time * 0.9}
                />
                {on ? (
                  <path
                    d={d}
                    fill="none"
                    stroke={c}
                    strokeWidth={3}
                    strokeDasharray="48 420"
                    strokeDashoffset={-time * 3}
                    strokeLinecap="round"
                  />
                ) : null}
              </g>
            );
          })}
          {state.bound ? (
            <text
              x={CARD_X - 40}
              y={CARD_Y + 100}
              fill={rgba(accent, 0.85)}
              fontFamily={FONT.mono}
              fontSize={15}
              textAnchor="end"
            >
              registerForm(el, {'{'}name: '{app.tool}'{'}'})
            </text>
          ) : null}
        </svg>

        {/* 三块业务窗口，横排摆在世界里 */}
        {APPS.map((it, i) => {
          const on = it.key === state.app;
          return (
            <div
              key={it.key}
              style={{
                position: 'absolute',
                left: i * GAP_X,
                top: 0,
                width: WIN_W,
                height: WIN_H,
              }}
            >
              <BridgeWindow
                app={it}
                accent={ACCENT[it.accent] ?? COLOR.accent}
                filled={on ? filled : 0}
                args={on ? state.args : []}
                review={on ? state.review : undefined}
                reviewIn={on ? reviewIn : 0}
                filling={on && filling}
              />
            </div>
          );
        })}

      {/* ------------------------------------------------ 工具卡 */}
      <div
        style={{
          position: 'absolute',
          left: CARD_X,
          top: CARD_Y,
          width: TW,
          padding: 24,
          borderRadius: 14,
          background: COLOR.bgSoft,
          border: `1.5px ${state.bound ? 'solid' : 'dashed'} ${
            state.bound ? rgba(accent, 0.5) : COLOR.border
          }`,
          opacity: state.bound ? 1 : 0.55,
        }}
      >
        <div style={{fontSize: 11, letterSpacing: 1.4, color: COLOR.textFaint}}>
          {state.bound ? '注册出来的工具' : '还没有声明'}
        </div>
        <div
          style={{
            marginTop: 8,
            fontFamily: FONT.mono,
            fontSize: 22,
            fontWeight: 600,
            color: state.bound ? accent : COLOR.textDim,
          }}
        >
          {state.bound ? app.tool : '—'}
        </div>

        <div
          style={{
            marginTop: 18,
            display: 'flex',
            flexDirection: 'column',
            gap: 8,
          }}
        >
          {app.fields.map((f, i) => {
            const has = i < filled;
            return (
              <div key={f.label} style={{display: 'flex', alignItems: 'baseline', gap: 10}}>
                <span
                  style={{
                    width: 78,
                    fontFamily: FONT.mono,
                    fontSize: 12,
                    color: COLOR.textFaint,
                  }}
                >
                  {f.label}
                </span>
                <span
                  style={{
                    flex: 1,
                    fontFamily: FONT.mono,
                    fontSize: 13,
                    color: has ? COLOR.text : COLOR.textFaint,
                    whiteSpace: 'nowrap',
                    overflow: 'hidden',
                    textOverflow: 'ellipsis',
                  }}
                >
                  {has ? state.args[i] : 'string'}
                </span>
              </div>
            );
          })}
        </div>

        <div
          style={{
            marginTop: 18,
            paddingTop: 14,
            borderTop: `1px solid ${COLOR.border}`,
            display: 'flex',
            flexDirection: 'column',
            gap: 6,
            fontSize: 12,
            lineHeight: 1.6,
            color: COLOR.textFaint,
          }}
        >
          <span>权限 = 当前登录用户</span>
          <span>审核 = 业务系统自己画</span>
          <span>不走 MCP，不另配鉴权</span>
        </div>

        <div
          style={{
            marginTop: 14,
            padding: '8px 12px',
            borderRadius: 7,
            background: '#10131A',
            border: `1px solid ${COLOR.border}`,
            fontFamily: FONT.mono,
            fontSize: 12,
            color: COLOR.textDim,
          }}
        >
          npm i @lumina/wrap
        </div>
      </div>
      </div>
    </div>
  );
};
