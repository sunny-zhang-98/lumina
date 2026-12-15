// 快切那五个场景的小页面 —— 不是文字，是页面上真的发生的一件事。
//
// 每个 case 的数据在 toolSdkActions.CASES 里，这里只按 kind 画。
// 颜色全部取自 theme.ts。

import React from 'react';
import {interpolate} from 'remotion';
import {COLOR, EASE, FONT} from '../theme';
import type {Case} from './toolSdkActions';

const clamp = {extrapolateLeft: 'clamp', extrapolateRight: 'clamp'} as const;
const clamp01 = (v: number) => Math.max(0, Math.min(1, v));
const ease = (v: number) =>
  interpolate(clamp01(v), [0, 1], [0, 1], {...clamp, easing: EASE.out});

const rgba = (hex: string, a: number) => {
  const n = parseInt(hex.slice(1), 16);
  return `rgba(${(n >> 16) & 255}, ${(n >> 8) & 255}, ${n & 255}, ${a})`;
};

const Win: React.FC<{title: string; children: React.ReactNode}> = ({title, children}) => (
  <div
    style={{
      width: '100%',
      height: '100%',
      display: 'flex',
      flexDirection: 'column',
      borderRadius: 14,
      border: `1.5px solid ${COLOR.border}`,
      background: COLOR.bgSoft,
      overflow: 'hidden',
    }}
  >
    <div
      style={{
        height: 46,
        display: 'flex',
        alignItems: 'center',
        gap: 10,
        padding: '0 20px',
        borderBottom: `1px solid ${COLOR.border}`,
        background: COLOR.surface2,
        fontSize: 18,
        color: COLOR.textDim,
      }}
    >
      <span style={{width: 8, height: 8, borderRadius: 999, background: COLOR.accentGreen}} />
      {title}
    </div>
    <div style={{flex: 1, padding: '18px 20px', overflow: 'hidden'}}>{children}</div>
  </div>
);

// ── 数据筛选 ────────────────────────────────────────────────────────────

const TablePage: React.FC<{c: Case; lt: number}> = ({c, lt}) => {
  const rows = c.rows ?? [];
  const hits = c.hits ?? [];
  const condIn = ease((lt - 16) / 14);
  const fadeP = clamp01((lt - 42) / 18);

  return (
    <Win title={c.win}>
      <div
        style={{
          display: 'flex',
          alignItems: 'center',
          gap: 10,
          height: 38,
          opacity: condIn,
          marginBottom: 12,
        }}
      >
        {(c.cond ?? []).map((k) => (
          <span
            key={k}
            style={{
              fontFamily: FONT.mono,
              fontSize: 17,
              padding: '5px 12px',
              borderRadius: 8,
              border: `1px solid ${COLOR.accent}`,
              color: COLOR.accent,
              background: rgba(COLOR.accent, 0.12),
            }}
          >
            {k}
          </span>
        ))}
        <span style={{marginLeft: 'auto', fontSize: 17, color: COLOR.textDim}}>
          {fadeP > 0.2 ? `命中 ${hits.length} 条` : ''}
        </span>
      </div>

      {rows.map((r, i) => {
        const hit = hits.includes(i);
        const o = hit ? 1 : 1 - fadeP * 0.88;
        const hot = hit && fadeP > 0.9;
        return (
          <div
            key={r}
            style={{
              display: 'flex',
              alignItems: 'center',
              height: 40,
              padding: '0 12px',
              borderRadius: 8,
              fontSize: 19,
              color: COLOR.text,
              opacity: o,
              background: hot ? rgba(COLOR.accent, 0.12) : 'transparent',
              border: `1px solid ${hot ? COLOR.accent : 'transparent'}`,
              marginBottom: 4,
            }}
          >
            {r}
          </div>
        );
      })}
    </Win>
  );
};

// ── 打开某个内容 ────────────────────────────────────────────────────────

const DetailPage: React.FC<{c: Case; lt: number}> = ({c, lt}) => {
  const files = c.files ?? [];
  const open = c.open ?? 0;
  const pick = ease((lt - 14) / 12);
  const bodyIn = ease((lt - 28) / 16);

  return (
    <Win title={c.win}>
      <div style={{display: 'flex', gap: 22}}>
        <div style={{width: 300, display: 'flex', flexDirection: 'column', gap: 10}}>
          {files.map((f, i) => {
            const on = i === open && pick > 0.5;
            return (
              <div
                key={f}
                style={{
                  padding: '12px 14px',
                  borderRadius: 9,
                  fontSize: 19,
                  color: on ? COLOR.text : COLOR.textDim,
                  border: `1px solid ${on ? COLOR.accent : COLOR.border}`,
                  background: on ? rgba(COLOR.accent, 0.12) : COLOR.panel,
                }}
              >
                {f}
              </div>
            );
          })}
        </div>

        <div
          style={{
            flex: 1,
            opacity: bodyIn,
            borderRadius: 12,
            border: `1px solid ${COLOR.border}`,
            background: COLOR.panel,
            padding: '16px 18px',
          }}
        >
          {(c.lines ?? []).map((l, i) => (
            <div
              key={l}
              style={{
                fontSize: 20,
                lineHeight: 1.9,
                color: i === 0 ? COLOR.accent : COLOR.text,
                fontFamily: i === 0 ? FONT.mono : FONT.family,
              }}
            >
              {l}
            </div>
          ))}
        </div>
      </div>
    </Win>
  );
};

// ── 填文案 ──────────────────────────────────────────────────────────────

const FormPage: React.FC<{c: Case; lt: number}> = ({c, lt}) => (
  <Win title={c.win}>
    {(c.lines ?? []).map((l, i) => {
      const [label, ...rest] = l.split('|');
      const value = rest.join('|');
      const p = clamp01((lt - 16 - i * 22) / 26);
      const typed = value.slice(0, Math.round(value.length * p));
      return (
        <div
          key={label}
          style={{display: 'flex', gap: 16, alignItems: 'flex-start', marginBottom: 16}}
        >
          <span style={{width: 84, fontSize: 19, color: COLOR.textDim, paddingTop: 10}}>
            {label}
          </span>
          <div
            style={{
              flex: 1,
              minHeight: 46,
              borderRadius: 10,
              border: `1px solid ${p > 0 ? COLOR.accent : COLOR.border}`,
              background: COLOR.panel,
              padding: '10px 14px',
              fontSize: 21,
              color: COLOR.text,
            }}
          >
            {typed || <span style={{color: COLOR.textFaint}}>—</span>}
          </div>
        </div>
      );
    })}
  </Win>
);

// ── 填大纲 ──────────────────────────────────────────────────────────────

const OutlinePage: React.FC<{c: Case; lt: number}> = ({c, lt}) => (
  <Win title={c.win}>
    {(c.lines ?? []).map((l, i) => {
      const p = ease((lt - 14 - i * 14) / 14);
      return (
        <div
          key={l}
          style={{
            display: 'flex',
            alignItems: 'center',
            gap: 16,
            height: 46,
            opacity: p,
            transform: `translateY(${Math.round((1 - p) * 8)}px)`,
          }}
        >
          <span
            style={{
              fontFamily: FONT.mono,
              fontSize: 18,
              color: COLOR.accent,
              width: 32,
            }}
          >
            {String(i + 1).padStart(2, '0')}
          </span>
          <span style={{fontSize: 22, color: COLOR.text}}>{l}</span>
        </div>
      );
    })}
  </Win>
);

// ── 填钩子 ──────────────────────────────────────────────────────────────

const HooksPage: React.FC<{c: Case; lt: number}> = ({c, lt}) => (
  <Win title={c.win}>
    <div style={{display: 'flex', flexDirection: 'column', gap: 12}}>
      {(c.lines ?? []).map((l, i) => {
        const p = ease((lt - 14 - i * 16) / 14);
        return (
          <div
            key={l}
            style={{
              display: 'flex',
              alignItems: 'center',
              gap: 14,
              borderRadius: 10,
              border: `1px solid ${COLOR.border}`,
              background: COLOR.panel,
              padding: '14px 18px',
              fontSize: 21,
              color: COLOR.text,
              opacity: p,
              transform: `translateY(${Math.round((1 - p) * 8)}px)`,
            }}
          >
            <span style={{fontFamily: FONT.mono, fontSize: 17, color: COLOR.accentWarm}}>
              {'ABC'[i]}
            </span>
            {l}
          </div>
        );
      })}
    </div>
  </Win>
);

export const CasePage: React.FC<{c: Case; lt: number}> = ({c, lt}) => {
  if (c.kind === 'table') return <TablePage c={c} lt={lt} />;
  if (c.kind === 'detail') return <DetailPage c={c} lt={lt} />;
  if (c.kind === 'form') return <FormPage c={c} lt={lt} />;
  if (c.kind === 'outline') return <OutlinePage c={c} lt={lt} />;
  return <HooksPage c={c} lt={lt} />;
};
