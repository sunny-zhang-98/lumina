// 全片统一样式的字幕条。
//
// 字幕不是一个「浮在画面上」的 div —— 它是一条有底的带子：
//   底部 160px 从 COLOR.bg 实色往上淡出，把下面的卡片/代码/连线遮掉，
//   文字落在带子正中。这样字幕永远不会和底下的白卡片糊在一起。
//
// 淡入也在这里算，场景不用管：
//   传 story + frame，组件自己去问「这句字幕是哪一帧开始说的」（story.noteStart），
//   换字时淡一下，不换字就一直亮着。
//   别让场景自己拿 starts[index(frame)] 算 —— 一堆 dur:0 的步骤会让帧每帧跳一次，
//   淡入每帧重来，字幕就闪。
//
// 两种摆法，视觉完全一致：
//   <SceneCaption story={S} frame={frame} />            浮在画面最底（绝对定位，遮住内容）
//   <SceneCaption story={S} frame={frame} inline />     占一行，把上面的内容顶上去
//
// 幕间字卡时传 fade={1 - cardOp} 让字幕退场，别和字卡两行字叠在一起。

import React from 'react';
import {interpolate} from 'remotion';
import {COLOR, FONT, SIZE} from '../theme';
import type {Story} from '../story';

/** 带子高度：文字 32px 一行约 45px，上下各留一半做呼吸 + 淡出空间 */
export const CAPTION_BAND = 160;

/** 淡入走多少帧 */
const FADE_IN = 10;

/** 带子实色的那一段占多少比例，剩下的是淡出 */
const SOLID = 0.45;

const clamp = {extrapolateLeft: 'clamp', extrapolateRight: 'clamp'} as const;

/** 有 noteStart 的 story —— 全片都用 makeStory 造，天然满足 */
type CaptionStory = Pick<Story<unknown, unknown>, 'note' | 'noteStart'>;

export const SceneCaption: React.FC<{
  /** 字幕来源：一句话一条 story，字幕换字由它自己判断 */
  story?: CaptionStory;
  /** 当前帧（配合 story 用） */
  frame?: number;
  /** 直接给文字（不走 story 时用） */
  text?: string;
  /** 字幕本体的不透明度 0~1（幕间字卡时传 0） */
  fade?: number;
  /** 占一行而不是浮在最底 */
  inline?: boolean;
  /** 单独传高度，顶上来时想省点空间 */
  height?: number;
}> = ({story, frame = 0, text, fade = 1, inline, height = CAPTION_BAND}) => {
  const t = story ? story.note(frame) : (text ?? '');
  if (!t) return null;

  // 换字那一刻起淡入；不换字就停在 1
  const since = story ? frame - story.noteStart(frame) : FADE_IN;
  const enter = interpolate(since, [0, FADE_IN], [0, 1], clamp);

  const op = fade * enter;

  const band: React.CSSProperties = {
    // 实色 → 淡出：文字落的那一段一定是实的，读不受底下干扰
    background: `linear-gradient(to top, ${COLOR.bg} 0%, ${COLOR.bg} ${SOLID * 100}%, transparent 100%)`,
    display: 'flex',
    alignItems: 'center',
    justifyContent: 'center',
    boxSizing: 'border-box',
    pointerEvents: 'none',
    opacity: op,
  };

  const label = (
    <div
      style={{
        fontFamily: FONT.family,
        fontSize: SIZE.text + 6, // 32px：比正文大一档，隔着投影也读得清
        lineHeight: 1.45,
        color: COLOR.text, // 深色，不再用 textDim（压缩后糊）
        textAlign: 'center',
        maxWidth: 1400,
        whiteSpace: 'pre-wrap',
        transform: `translateY(${Math.round((1 - enter) * 8)}px)`,
      }}
    >
      {t}
    </div>
  );

  if (inline) {
    return (
      <div style={{...band, height, flexShrink: 0}}>{label}</div>
    );
  }

  return (
    <div
      style={{
        ...band,
        position: 'absolute',
        left: 0,
        right: 0,
        bottom: 0,
        height,
      }}
    >
      {label}
    </div>
  );
};
