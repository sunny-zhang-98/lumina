// 把一个 story 的全部音效摆到时间轴上。
//
// 用法（场景根里一行）：
//   <StorySfx story={OPENING_STORY} />
//
// 帧位由 sfxTrack 从 story 的 step 推出来，和 action 同源 ——
// 场景里不再手写 <Sequence from={...}>，story 一改音效跟着走。
//
// ⚠️ 当前状态：**全片音效已关闭**（用户要求：只留 BGM）。
//    组件保留接口、直接返回 null —— 各场景里的 <StorySfx ... /> 不用动，
//    想恢复音效时把下面 `if (MUTED) return null;` 这行删掉即可。

import React from 'react';
import {Audio, Sequence} from 'remotion';
import {SFX, SFX_VOLUME} from '../sfx';
import {sfxTrack} from '../sfxTrack';
import type {ActionDef, Story} from '../timeline/timeline';

/** 全片音效总开关。true = 一声都不发，只有 BGM。 */
const MUTED = true;

export const StorySfx: React.FC<{
  story: Story<any, any>;
  /** 场景自己的动作登记表（音效默认值在里面） */
  defs: Record<string, ActionDef<any>>;
  /** 整体音量倍率。有配音后压一档就改这里 */
  volume?: number;
  /** 只放某些名字（试听时用），不给 = 全放。
   *  传 SPARSE_SFX 就是「只留 send/reply/chime」的精简档 */
  only?: readonly string[];
}> = ({story, defs, volume = 1, only}) => {
  if (MUTED) return null;

  const cues = sfxTrack(story, defs, only ? {only: only as never} : undefined);

  return (
    <>
      {cues.map((c, i) => (
        <Sequence key={`${c.name}-${c.at}-${i}`} from={c.at} durationInFrames={120}>
          {/* 120 帧（4s）窗口：Audio 自身时长到了就自然停（settle 0.6s 等），
              窗口只是上限，不再截断长尾音 */}
          <Audio src={SFX[c.name]} volume={SFX_VOLUME[c.name] * volume} />
        </Sequence>
      ))}
    </>
  );
};
