import React from 'react';
import {AbsoluteFill} from 'remotion';
import {COLOR, FONT, SIZE, SPACE} from '../theme';

export const Scene: React.FC<{children: React.ReactNode}> = ({children}) => (
  <AbsoluteFill
    style={{
      backgroundColor: COLOR.bg,
      fontFamily: FONT.family,
      color: COLOR.text,
      padding: SPACE.page,
      justifyContent: 'center',
      alignItems: 'center',
    }}
  >
    {children}
  </AbsoluteFill>
);

export const Title: React.FC<{
  children: React.ReactNode;
  size?: number;
  color?: string;
  align?: 'center' | 'left';
}> = ({children, size = SIZE.h2, color = COLOR.text, align = 'center'}) => (
  <div style={{fontSize: size, fontWeight: 700, color, textAlign: align}}>
    {children}
  </div>
);

export const Caption: React.FC<{children: React.ReactNode}> = ({children}) => (
  <div
    style={{
      fontSize: SIZE.body,
      color: COLOR.textDim,
      marginTop: 24,
      textAlign: 'center',
      maxWidth: 1200,
      lineHeight: 1.6,
    }}
  >
    {children}
  </div>
);
