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
import {BGM_ATTACK, BGM_CROSSFADE, BGM_GAP, BGM_MASTER, bgmForChapter, buildIntensityAt, layerGain} from './bgm';
import {cardDuckSpans, duckGainAt} from './cardDuck';

/** 把布局切成「主题段」：相邻章节主题相同则合并成一段。
 *  每段有自己的 from / dur / theme —— Main 里一个 <Sequence> 挂一个主题。 */
type ThemeSeg = {from: number; dur: number; theme: ReturnType<typeof bgmForChapter>};

const buildThemeSegs = (
  layout: {id: string; from: number; durationInFrames: number}[],
): ThemeSeg[] => {
  const segs: ThemeSeg[] = [];
  for (const ch of layout) {
    const theme = bgmForChapter(ch.id);
    const prev = segs[segs.length - 1];
    if (prev && prev.theme === theme) {
      prev.dur += ch.durationInFrames;
    } else {
      segs.push({from: ch.from, dur: ch.durationInFrames, theme});
    }
  }
  return segs;
};

export const Main: React.FC = () => {
  ensureFonts();
  const layout = starts();
  const themeSegs = buildThemeSegs(layout);
  // 全片强度曲线：intro 低 → main 缓升 → CompareDemo 峰值 → outro 急收
  const intensityAt = buildIntensityAt(layout);
  // 幕间字时间表：字出现时 BGM 让路（压 9dB），不再靠钟声 cue
  const duckSpans = cardDuckSpans();

  return (
    <AbsoluteFill
      style={{
        backgroundColor: COLOR.bg,
      }}
    >
      {/* BGM：按主题段挂。
          段尾淡出（渐弱）→ 留出「停一下」的空隙；
          段首**不淡入**，直接从 0 帧满音量踩进来 —— 「停一下 + 马上兴奋」
          的听感来自这个「空隙 → 砸入」的对比，不是 crossfade。
          只保留 2 帧极短防爆点（避免波形起点不连续造成的「咔」）。 */}
      <Track name="BGM">
        {themeSegs.map((seg, i) => {
          const {loopFrames, layers} = seg.theme;
          const isLast = i === themeSegs.length - 1;
          const fadeIn = BGM_ATTACK;
          // 段尾**不渐弱**：直接停，留出一小段空白（GAP）。
          // 只有最后一段（片尾）才用长淡出收尾 —— 那是真的结束。
          const fadeOut = isLast ? BGM_CROSSFADE * 1.5 : 0;
          const gap = isLast ? 0 : BGM_GAP;
          return (
            <Sequence
              key={`bgm-${i}`}
              name={`BGM ${i}`}
              from={seg.from}
              durationInFrames={seg.dur}
            >
              {layers.map((layer, j) => (
                <Loop key={j} durationInFrames={loopFrames}>
                  <Audio
                    src={layer.src}
                    volume={(f) => {
                      // 段尾留白：最后 gap 帧直接静音（不渐弱，硬切）
                      if (gap > 0 && f >= seg.dur - gap) return 0;
                      return (
                        layer.volume *
                        BGM_MASTER *
                        // 全局强度：按层分级响应（高潮时 brass/riser 渐入）
                        layerGain(layer, intensityAt(seg.from + f)) *
                        // 幕间字：BGM 让路（ducking）
                        duckGainAt(duckSpans, seg.from + f) *
                        // 段首：2 帧防爆点（不是渐入 —— 段首直接满音量）
                        interpolate(f, [0, fadeIn], [0, 1], {
                          extrapolateLeft: 'clamp',
                          extrapolateRight: 'clamp',
                        }) *
                        // 段尾：只有最后一段淡出（fadeOut=0 时这段是直通）
                        fadeOut > 0
                          ? interpolate(f, [seg.dur - fadeOut, seg.dur], [1, 0], {
                              extrapolateLeft: 'clamp',
                              extrapolateRight: 'clamp',
                            })
                          : 1
                      );
                    }}
                  />
                </Loop>
              ))}
            </Sequence>
          );
        })}
      </Track>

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
