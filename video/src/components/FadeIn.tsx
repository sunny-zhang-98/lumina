import React from 'react';
import {interpolate, useCurrentFrame, useVideoConfig} from 'remotion';
import {EASE} from '../theme';

/** 简单淡入 + 上移，用于绝大多数元素入场 */
export const FadeIn: React.FC<{
  delay?: number;
  duration?: number;
  y?: number;
  children: React.ReactNode;
  style?: React.CSSProperties;
}> = ({delay = 0, duration = 20, y = 24, children, style}) => {
  const frame = useCurrentFrame();
  const {fps} = useVideoConfig();
  const d = (duration / 30) * fps;

  const opacity = interpolate(frame - delay, [0, d], [0, 1], {
    extrapolateLeft: 'clamp',
    extrapolateRight: 'clamp',
    easing: EASE.out,
  });
  const translate = interpolate(frame - delay, [0, d], [y, 0], {
    extrapolateLeft: 'clamp',
    extrapolateRight: 'clamp',
    easing: EASE.out,
  });

  return (
    <div style={{opacity, transform: `translateY(${translate}px)`, ...style}}>
      {children}
    </div>
  );
};
