import React from 'react';
import {interpolate, useCurrentFrame} from 'remotion';
import {COLOR, EASE} from '../theme';

/** SVG 连线：按 progress 描线。颜色取自 theme.ts */
export const FlowEdge: React.FC<{
  d: string;
  color?: string;
  width?: number;
  delay?: number;
  duration?: number;
  arrow?: boolean;
}> = ({d, color = COLOR.border, width = 2, delay = 0, duration = 20, arrow}) => {
  const frame = useCurrentFrame();
  const p = interpolate(frame - delay, [0, duration], [0, 1], {
    extrapolateLeft: 'clamp',
    extrapolateRight: 'clamp',
    easing: EASE.inOut,
  });

  return (
    <g>
      <path
        d={d}
        fill="none"
        stroke={color}
        strokeWidth={width}
        strokeDasharray="1 0"
        pathLength={1}
        strokeDashoffset={1 - p}
        opacity={p > 0 ? 1 : 0}
      />
      {arrow && p > 0.9 ? (
        <circle r={4} fill={color}>
          <animateMotion dur="1s" repeatCount="indefinite" path={d} />
        </circle>
      ) : null}
    </g>
  );
};
