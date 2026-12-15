// AI 看完当前表单给的三条建议。第一条会被「按建议改写」采纳。
// 颜色全部取自 theme.ts。

import React from 'react';
import {COLOR, FONT} from '../theme';
import {SUGGESTIONS} from './toolSdkActions';

const rgba = (hex: string, a: number) => {
  const n = parseInt(hex.slice(1), 16);
  return `rgba(${(n >> 16) & 255}, ${(n >> 8) & 255}, ${n & 255}, ${a})`;
};

export const SuggestionCards: React.FC<{t: number}> = ({t}) => {
  const shown = t < 0 ? 0 : Math.min(3, Math.floor(t / 60) + 1);
  const accepted = t >= 300;

  return (
    <div style={{display: 'flex', flexDirection: 'column', gap: 12}}>
      {SUGGESTIONS.slice(0, shown).map((s, i) => {
        const on = accepted && i === 0;
        return (
          <div
            key={s.title}
            style={{
              borderRadius: 10,
              border: `1px solid ${on ? COLOR.accentGreen : COLOR.border}`,
              background: on ? rgba(COLOR.accentGreen, 0.12) : COLOR.panel,
              padding: '12px 16px',
            }}
          >
            <div
              style={{
                display: 'flex',
                justifyContent: 'space-between',
                alignItems: 'center',
              }}
            >
              <span style={{fontSize: 21, color: COLOR.text}}>{s.title}</span>
              {on ? (
                <span
                  style={{
                    fontSize: 15,
                    color: COLOR.accentGreen,
                    fontFamily: FONT.mono,
                  }}
                >
                  已采纳
                </span>
              ) : null}
            </div>
            <div style={{fontSize: 18, color: COLOR.textDim, marginTop: 6}}>{s.body}</div>
          </div>
        );
      })}
    </div>
  );
};
