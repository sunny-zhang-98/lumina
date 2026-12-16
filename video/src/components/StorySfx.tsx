// 把一个 story 的全部音效摆到时间轴上。
//
// 用法（场景根里一行）：
//   <StorySfx story={OPENING_STORY} />
//
// 帧位由 sfxTrack 从 story 的 step 推出来，和 action 同源 ——
// 场景里不再手写 <Sequence from={...}>，story 一改音效跟着走。

import React from 'react';
import {Audio, Sequence} from 'remotion';
import {SFX, SFX_VOLUME} from '../sfx';
import {sfxTrack} from '../sfxTrack';
import type {ActionDef, Story} from '../timeline/timeline';

export const StorySfx: React.FC<{
  story: Story<any, any>;
  /** 场景自己的动作登记表（音效默认值在里面） */
  defs: Record<string, ActionDef<any>>;
  /** 整体音量倍率。有配音后压一档就改这里 */
  volume?: number;
  /** 只放某些名字（试听时用），不给 = 全放 */
  only?: string[];
}> = ({story, defs, volume = 1, only}) => {
  const cues = sfxTrack(story, defs).filter((c) => !only || only.includes(c.name));

  return (
    <>
      {cues.map((c, i) => (
        <Sequence key={`${c.name}-${c.at}-${i}`} from={c.at} durationInFrames={60}>
          <Audio src={SFX[c.name]} volume={SFX_VOLUME[c.name] * volume} />
        </Sequence>
      ))}
    </>
  );
};
