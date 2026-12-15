// 一个工具定义长什么样。
//
// 上半是「谁都有」的几行（名字、描述、参数、实现），扫一眼就过；
// 下半是 Lumina 额外给的：简写模板、预览、审核归属、视图渲染。一项项点亮。
//
// 颜色全部取自 theme.ts。

import React from 'react';
import {interpolate} from 'remotion';
import {COLOR, EASE, FONT} from '../theme';

const rgba = (hex: string, a: number) => {
  const n = parseInt(hex.slice(1), 16);
  return `rgba(${(n >> 16) & 255}, ${(n >> 8) & 255}, ${n & 255}, ${a})`;
};

type Row = {no: number; text: string; dim: boolean; ours?: number};

const ROWS: Row[] = [
  {no: 1, text: 'const plugin = definePlugin({', dim: true},
  {no: 2, text: "  id: 'oa',", dim: true},
  {no: 3, text: "  label: '请假申请',", dim: true},
  {no: 4, text: '  tools: {', dim: true},
  {no: 5, text: '    leave_create: {', dim: true},
  {no: 6, text: "      chineseName: '提交请假申请',", dim: true},
  {no: 7, text: "      description: '在 OA 里提交一条请假申请',", dim: true},
  {no: 8, text: "      parameters: { type: 'object', properties: { … } },", dim: true},
  {no: 9, text: '      async run({type, days}) { … },', dim: true},
  {no: 10, text: '', dim: true},
  {
    no: 11,
    text: "      paramsText: '请{{ type }} {{ days }} 天，从 {{ start }} 起',",
    dim: false,
    ours: 0,
  },
  {
    no: 12,
    text: "      preview: (a) => ({ result: `将提交：${a.type} ${a.days} 天` }),",
    dim: false,
    ours: 1,
  },
  {no: 13, text: "      approval: 'plugin',", dim: false, ours: 2},
  {
    no: 14,
    text: "      viewHtml: '<div class=\"leave-form\">…</div>',",
    dim: false,
    ours: 3,
  },
  {no: 15, text: '    },', dim: true},
  {no: 16, text: '  },', dim: true},
  {no: 17, text: '})', dim: true},
  {
    no: 18,
    text: "plugin.connect({ url: 'ws://localhost:3000/api/plugin-ws', token })",
    dim: true,
  },
];

const PER = 66;
const LINE_H = 33;

const clamp = {extrapolateLeft: 'clamp', extrapolateRight: 'clamp'} as const;

const card: React.CSSProperties = {
  border: `1px solid ${COLOR.border}`,
  borderRadius: 14,
  background: COLOR.panel,
  padding: '26px 30px',
};

const kicker: React.CSSProperties = {
  fontFamily: FONT.mono,
  fontSize: 18,
  letterSpacing: 1,
  color: COLOR.accent,
  marginBottom: 14,
};

const dim: React.CSSProperties = {
  fontSize: 19,
  color: COLOR.textDim,
  marginTop: 14,
};

const demo = (lit: number): React.ReactNode => {
  if (lit === 0)
    return (
      <div style={card}>
        <div style={kicker}>paramsText</div>
        <div style={{fontFamily: FONT.mono, fontSize: 28, color: COLOR.text}}>
          请年假 3 天，从 6/3 起
        </div>
        <div style={dim}>卡片收起时就是这一行，不是一串 JSON</div>
      </div>
    );
  if (lit === 1)
    return (
      <div style={card}>
        <div style={kicker}>preview</div>
        <div style={{fontSize: 26, color: COLOR.text}}>将提交：年假 3 天 · 6/3 起</div>
        <div style={dim}>审批之前，你先看到这一行</div>
      </div>
    );
  if (lit === 2)
    return (
      <div style={card}>
        <div style={kicker}>approval</div>
        <div style={{display: 'flex', gap: 14}}>
          <div
            style={{
              padding: '10px 20px',
              borderRadius: 8,
              border: `1px solid ${COLOR.border}`,
              fontSize: 22,
              color: COLOR.textDim,
            }}
          >
            宿主审核
          </div>
          <div
            style={{
              padding: '10px 20px',
              borderRadius: 8,
              border: `1px solid ${COLOR.accentPurple}`,
              background: rgba(COLOR.accentPurple, 0.14),
              fontSize: 22,
              color: COLOR.text,
            }}
          >
            业务系统审核
          </div>
        </div>
        <div style={dim}>这条工具的确认框，弹在它自己的页面上</div>
      </div>
    );
  if (lit === 3)
    return (
      <div style={card}>
        <div style={kicker}>viewHtml · render</div>
        <div
          style={{
            padding: '14px 18px',
            borderRadius: 10,
            border: `1px solid ${COLOR.accentGreen}`,
            background: rgba(COLOR.accentGreen, 0.12),
            fontSize: 24,
            color: COLOR.text,
          }}
        >
          ✓ OA-20240603-1024 已创建
        </div>
        <div style={dim}>参数和结果，都用你自己的组件渲染</div>
      </div>
    );
  return null;
};

export const ToolSpec: React.FC<{t: number}> = ({t}) => {
  const fadeIn = interpolate(t, [0, 20], [0, 1], {...clamp, easing: EASE.out});
  const lit = t < 90 ? -1 : Math.min(3, Math.floor((t - 90) / PER));

  return (
    <div style={{position: 'absolute', inset: 0, fontFamily: FONT.family}}>
      {/* 代码窗 */}
      <div
        style={{
          position: 'absolute',
          left: 100,
          top: 150,
          width: 1040,
          height: 700,
          borderRadius: 14,
          border: `1px solid ${COLOR.border}`,
          background: COLOR.bgSoft,
          overflow: 'hidden',
          opacity: fadeIn,
        }}
      >
        <div
          style={{
            height: 44,
            display: 'flex',
            alignItems: 'center',
            gap: 14,
            padding: '0 20px',
            borderBottom: `1px solid ${COLOR.border}`,
            background: COLOR.surface2,
          }}
        >
          <span style={{fontFamily: FONT.mono, fontSize: 18, color: COLOR.textDim}}>
            tools.ts
          </span>
          <span style={{fontFamily: FONT.mono, fontSize: 15, color: COLOR.textFaint}}>
            definePlugin
          </span>
        </div>

        <div style={{padding: '16px 0'}}>
          {ROWS.map((r) => {
            const hi = r.ours !== undefined && r.ours === lit;
            return (
              <div
                key={r.no}
                style={{
                  display: 'flex',
                  alignItems: 'center',
                  height: LINE_H,
                  background: hi ? rgba(COLOR.accent, 0.14) : 'transparent',
                }}
              >
                <span
                  style={{
                    width: 56,
                    paddingRight: 16,
                    textAlign: 'right',
                    fontFamily: FONT.mono,
                    fontSize: 17,
                    color: COLOR.textFaint,
                  }}
                >
                  {r.no}
                </span>
                <span
                  style={{
                    fontFamily: FONT.mono,
                    fontSize: 20,
                    color: r.dim ? COLOR.textFaint : COLOR.text,
                    opacity: r.dim ? 0.55 : 1,
                    whiteSpace: 'pre',
                  }}
                >
                  {r.text}
                </span>
              </div>
            );
          })}
        </div>
      </div>

      {/* 右侧效果位 */}
      <div style={{position: 'absolute', left: 1200, top: 220, width: 620}}>
        {demo(lit)}
      </div>
    </div>
  );
};
