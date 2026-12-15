import React from 'react';
import {Composition} from 'remotion';
import {Main} from './Main';
import {FPS, WIDTH, HEIGHT} from './theme';
import {CHAPTERS, chapterFrames, totalFrames} from './timeline';
import {SCENES} from './scenes';

export const RemotionRoot: React.FC = () => (
  <>
    {/* 主片：整条讲完 */}
    <Composition
      id="Main"
      component={Main}
      durationInFrames={totalFrames()}
      fps={FPS}
      width={WIDTH}
      height={HEIGHT}
    />

    {/* 每章节单独注册，便于在 Studio 里单独调、单独渲染 */}
    {CHAPTERS.map((c) => {
      const Comp = SCENES[c.id] as React.ComponentType<Record<string, unknown>>;
      if (!Comp) return null;
      return (
        <Composition
          key={c.id}
          id={c.id}
          component={Comp}
          durationInFrames={chapterFrames(c)}
          fps={FPS}
          width={WIDTH}
          height={HEIGHT}
          defaultProps={c.props ?? {}}
        />
      );
    })}
  </>
);
