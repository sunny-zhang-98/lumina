// 占位块：先不接真组件，只看「焦点接力」这件事本身。
//
// 三种状态：
//   idle   还没轮到 —— 压到几乎看不见，观众不用管它
//   active 正在变 —— 亮起来、边框染色、底部有一条进度在走
//   done   已经讲过 —— 暗下去但留着，让观众记住走过哪

import React from 'react';
import {COLOR, FONT} from '../theme';

const rgba = (hex: string, a: number) => {
  const n = parseInt(hex.slice(1), 16);
  return `rgba(${(n >> 16) & 255}, ${(n >> 8) & 255}, ${n & 255}, ${a})`;
};

export type Phase = 'idle' | 'active' | 'done';

export const Placeholder: React.FC<{
  name: string;
  sub: string;
  /** 主题色 */
  tone: string;
  phase: Phase;
  /** 0~1，只有 active 时用得上 */
  progress: number;
  width: number;
  height: number;
  /** 中心那块放大一点显示 */
  lead?: boolean;
}> = ({name, sub, tone, phase, progress, width, height, lead}) => {
  const on = phase === 'active';
  const dim = phase === 'idle';
  const border = on ? rgba(tone, 0.85) : dim ? COLOR.border : rgba(tone, 0.3);

  return (
    <div
      style={{
        width,
        height,
        display: 'flex',
        flexDirection: 'column',
        padding: lead ? '26px 28px' : '18px 20px',
        borderRadius: 14,
        background: on ? rgba(tone, 0.1) : COLOR.bgSoft,
        border: `1.5px solid ${border}`,
        boxShadow: on ? `0 0 0 4px ${rgba(tone, 0.12)}, 0 18px 40px rgba(0,0,0,0.4)` : 'none',
        opacity: dim ? 0.22 : on ? 1 : 0.65,
        transform: `scale(${on ? 1.02 : 1})`,
      }}
    >
      <div
        style={{
          fontSize: lead ? 26 : 21,
          fontWeight: 700,
          color: on ? COLOR.text : COLOR.textDim,
          letterSpacing: 0.5,
        }}
      >
        {name}
      </div>
      <div
        style={{
          marginTop: 6,
          fontSize: lead ? 15 : 13,
          color: COLOR.textFaint,
          fontFamily: FONT.mono,
        }}
      >
        {sub}
      </div>

      <div style={{flex: 1}} />

      {/* 内容占位：三条假的行，说明这里有一块真实内容 */}
      <div style={{display: 'flex', flexDirection: 'column', gap: 7}}>
        {[0.72, 0.5, 0.62].map((w, i) => (
          <div
            key={i}
            style={{
              height: 8,
              width: `${w * 100}%`,
              borderRadius: 4,
              background: on ? rgba(tone, 0.35) : rgba(COLOR.textFaint, 0.18),
            }}
          />
        ))}
      </div>

      {/* 底部：active 时进度条在走 */}
      <div
        style={{
          marginTop: 12,
          height: 3,
          borderRadius: 2,
          background: rgba(COLOR.textFaint, 0.16),
          overflow: 'hidden',
        }}
      >
        <div
          style={{
            height: '100%',
            width: `${Math.round(progress * 100)}%`,
            background: tone,
          }}
        />
      </div>
    </div>
  );
};
