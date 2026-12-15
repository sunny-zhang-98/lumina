// 片尾的项目 logo：一个会转的宝石球。
//
// logo.png 是白底图。浅色主题下直接用它，不再 invert（原来在深底上要把白抠掉）。
// 白底和纸面底色很接近，所以给球加一圈很淡的投影把边界托出来。
// 3D 是假的：透视里绕 Y 轴转 + 一层扫过去的高光 + 背后的光晕。

import React from 'react';
import {Img, interpolate, staticFile} from 'remotion';
import {COLOR, EASE} from '../theme';

const CLAMP = {extrapolateLeft: 'clamp', extrapolateRight: 'clamp'} as const;

const hexA = (hex: string, a: number) => {
  const n = parseInt(hex.slice(1), 16);
  return `rgba(${(n >> 16) & 255}, ${(n >> 8) & 255}, ${n & 255}, ${a})`;
};

export const LogoMark: React.FC<{size?: number; t: number}> = ({size = 240, t}) => {
  const p = interpolate(t, [0, 36], [0, 1], {...CLAMP, easing: EASE.out});

  // 入场：从 -78° 翻到 0；之后绕 Y 轴慢慢摆。
  const enter = (1 - p) * -78;
  const swing = Math.sin((t / 120) * Math.PI * 2) * 12 * p;
  const tilt = Math.sin((t / 170) * Math.PI * 2) * 5 + 6;

  // 高光：每 90 帧扫过一次
  const hl = ((t * 1.5) % 150) - 25;

  return (
    <div
      style={{
        position: 'relative',
        width: size,
        height: size,
        perspective: 1200,
        opacity: p,
      }}
    >
      {/* 背后的光晕：浅底上要很淡，否则糊成一团 */}
      <div
        style={{
          position: 'absolute',
          inset: -size * 0.28,
          borderRadius: '50%',
          background: `radial-gradient(circle, ${hexA(COLOR.accent, 0.14)} 0%, transparent 62%)`,
          filter: 'blur(22px)',
        }}
      />

      <div
        style={{
          position: 'absolute',
          inset: 0,
          transformStyle: 'preserve-3d',
          transform: `rotateY(${enter + swing}deg) rotateX(${tilt}deg) scale(${0.86 + 0.14 * p})`,
        }}
      >
        <Img
          src={staticFile('logo.png')}
          style={{
            width: size,
            height: size,
            display: 'block',
          }}
        />

        {/* 扫过去的高光，裁在球面里。浅底不能 screen，用 normal 压低不透明度 */}
        <div
          style={{
            position: 'absolute',
            inset: 0,
            backgroundImage:
              'linear-gradient(112deg, transparent 40%, rgba(255,255,255,0.44) 50%, transparent 60%)',
            backgroundSize: '300% 100%',
            backgroundPosition: `${hl}% 0`,
            opacity: 0.7,
            WebkitMaskImage:
              'radial-gradient(circle at 50% 50%, #000 46%, transparent 52%)',
            maskImage: 'radial-gradient(circle at 50% 50%, #000 46%, transparent 52%)',
          }}
        />
      </div>

      {/* 底下一点投影：浅底上改成灰，不再用蓝 */}
      <div
        style={{
          position: 'absolute',
          left: '50%',
          bottom: -size * 0.06,
          width: size * 0.66,
          height: size * 0.09,
          transform: 'translateX(-50%)',
          borderRadius: '50%',
          background: COLOR.shadow,
          filter: 'blur(10px)',
          opacity: p,
        }}
      />

      {/* 一圈很淡的边界，把白底球和纸面分开 */}
      <div
        style={{
          position: 'absolute',
          inset: 0,
          borderRadius: '50%',
          boxShadow: `inset 0 0 40px ${hexA(COLOR.accent, 0.12)}`,
          pointerEvents: 'none',
        }}
      />
    </div>
  );
};

export const LOGO_COLOR = COLOR.accent;
