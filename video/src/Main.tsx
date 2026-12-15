import React from 'react';
import {
  AbsoluteFill,
  Audio,
  Loop,
  Sequence,
  staticFile,
  Track,
  interpolate,
} from 'remotion';
import {CHAPTERS, starts} from './timeline';
import {SCENES} from './scenes';
import {COLOR} from './theme';
import {ensureFonts} from './fonts';
import {BGM_BASS_VOLUME, BGM_BEAT_VOLUME, SFX_BGM_BASS, SFX_BGM_BEAT} from './sfx';

/** BGM：一小节 4 秒（60BPM / 4 拍 / 120 帧），<Loop> 铺满整片，
 *  但在 Outro 之前就淡出 —— 收尾要安静。 */
const BGM_FRAMES = 120;
/** 淡出用多少帧 */
const BGM_FADE = 45;

export const Main: React.FC = () => {
  ensureFonts();
  const layout = starts();

  // BGM 总长 = 到 Outro 章节起点（不含 Outro 本身）
  const outro = layout.find((l) => l.id === 'OutroDemo');
  const bgmEnd = outro ? outro.from : layout[layout.length - 1].from + layout[layout.length - 1].durationInFrames;

  return (
    <AbsoluteFill
      style={{
        backgroundColor: COLOR.bg,
        translate: '-1px 0px'
      }}
    >
      {/* 弱背景鼓点：整片铺底，Outro 前淡出 */}
      <Loop durationInFrames={BGM_FRAMES}>
        <Audio
          src={SFX_BGM_BEAT}
          volume={(f) =>
            interpolate(
              f,
              [bgmEnd - BGM_FADE, bgmEnd],
              [BGM_BEAT_VOLUME, 0],
              {extrapolateLeft: 'clamp', extrapolateRight: 'clamp'}
            )
          }
        />
      </Loop>
      {/* 弱背景贝斯线：和鼓点同拍，更弱一档 */}
      <Loop durationInFrames={BGM_FRAMES}>
        <Audio
          src={SFX_BGM_BASS}
          volume={(f) =>
            interpolate(
              f,
              [bgmEnd - BGM_FADE, bgmEnd],
              [BGM_BASS_VOLUME, 0],
              {extrapolateLeft: 'clamp', extrapolateRight: 'clamp'}
            )
          }
        />
      </Loop>
      <Track name="Chapters">
        {layout.map(({id, from, durationInFrames}) => {
          const Comp = SCENES[id];
          const chapter = CHAPTERS.find((c) => c.id === id);
          if (!Comp) return null;
          return (
            <Sequence
              key={id}
              name={id}
              from={from}
              durationInFrames={durationInFrames}
            >
              <Comp />
              {chapter?.audio ? <Audio src={staticFile(chapter.audio)} /> : null}
            </Sequence>
          );
        })}
      </Track>
    </AbsoluteFill>
  );
};
