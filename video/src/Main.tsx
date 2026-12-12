import React from 'react';
import {AbsoluteFill, Audio, Sequence, staticFile} from 'remotion';
import {CHAPTERS, starts} from './timeline';
import {SCENES} from './scenes';
import {COLOR} from './theme';
import {ensureFonts} from './fonts';

export const Main: React.FC = () => {
  ensureFonts();
  const layout = starts();

  return (
    <AbsoluteFill style={{backgroundColor: COLOR.bg}}>
      {layout.map(({id, from, durationInFrames}) => {
        const Comp = SCENES[id];
        const chapter = CHAPTERS.find((c) => c.id === id);
        if (!Comp) return null;
        return (
          <Sequence key={id} from={from} durationInFrames={durationInFrames}>
            <Comp />
            {chapter?.audio ? <Audio src={staticFile(chapter.audio)} /> : null}
          </Sequence>
        );
      })}
    </AbsoluteFill>
  );
};
