import React from 'react';
import {Img, staticFile} from 'remotion';

/** 真实 UI 截图：默认轻微缩放/位移做视差，避免死板 */
export const Shot: React.FC<{
  src: string; // public/shots 下的文件名
  width?: number;
  height?: number;
  scaleFrom?: number;
  scaleTo?: number;
  style?: React.CSSProperties;
}> = ({src, width, height, scaleFrom, scaleTo, style}) => (
  <div style={{overflow: 'hidden', borderRadius: 12, ...style}}>
    <Img
      src={staticFile(`shots/${src}`)}
      style={{
        width,
        height,
        objectFit: 'cover',
        display: 'block',
        transform: `scale(${scaleFrom ?? scaleTo ?? 1})`,
      }}
    />
  </div>
);
