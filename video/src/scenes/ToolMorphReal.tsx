// 同一条工具调用的三跳 —— 全程真组件，没有一处是画的示意图。
//
//   消息（ContextCompare）→ 策略编辑（PolicyEditor）→ 裁决流水线（PolicyPipeline）→ 回到消息
//
// 每段都是组件按自己 story 的某一刻定格，所以画面本身是静止的；
// 动的只有「怎么换」：谁来挡谁（clipPath）、谁在退（opacity + scale）。
//
// 原来那版是手画的卡片 morph，这版把卡片换成了真的。

import React from 'react';
import {AbsoluteFill, Audio, Easing, interpolate, Sequence, useCurrentFrame} from 'remotion';
import {COLOR, FONT} from '../theme';
import {CANVAS_ID, ClickCursor, useClickCursor, type ClickStep} from '../components/ClickCursor';
import {ContextCompare} from '../components/ContextCompare';
import {PolicyEditor} from '../components/PolicyEditor';
import {PolicyPipeline} from '../components/PolicyPipeline';
import {SceneCaption} from '../components/SceneCaption';
import {MSG_STORY, POLICY_STORY} from './travelFlows';
import {EDITOR_STORY} from './EditorDemo';
import {SFX_CLICK, SFX_CUT} from '../sfx';

// ---------------------------------------------------------------- 时间点

/** ① 消息：清 dist，工具卡待确认 */
const A_END = 240;
/** ② 策略编辑：那 7 行 Lua */
const B_END = 440;
/** ③ 流水线：两条支路合并成 deny */
const C_END = 600;
/** ④ 回到消息：已拒绝 */

export const TOOL_MORPH_REAL_FRAMES = 720;

const CLAMP = {extrapolateLeft: 'clamp', extrapolateRight: 'clamp'} as const;
const MORPH = Easing.bezier(0.5, 0, 0.12, 1);

/** 光标只在第一段用：走过去，点在「拒绝」上 */
const CLICKS: ClickStep[] = [{from: 110, duration: 80, target: 'a3-0-reject', pressAt: 76}];

const caption = (f: number): string => {
  if (f < 100) return '清掉旧的 dist —— 它要跑一条 shell 命令';
  if (f < A_END) return '递归删除是危险操作，先过策略';
  if (f < B_END) return '策略就是一段 Lua：命中 rm -rf 就返回 deny';
  if (f < C_END) return '危险检测和黑名单两条支路并行，最后合并成结论';
  return '拒绝落回消息里：没有执行，原因就写在上面';
};

// ---------------------------------------------------------------- 音效

const Sfx: React.FC = () => (
  <>
    <Sequence from={186} durationInFrames={20} layout="none">
      <Audio src={SFX_CLICK} volume={0.7} />
    </Sequence>
    <Sequence from={C_END} durationInFrames={26} layout="none">
      <Audio src={SFX_CUT} volume={0.5} />
    </Sequence>
  </>
);

// ---------------------------------------------------------------- 分段

/** ① 消息：真组件铺满一屏，光标点那条待确认的调用 */
const MsgScene: React.FC<{time: number; fade: number; cursor: ReturnType<typeof useClickCursor>}> = ({
  time,
  fade,
  cursor,
}) => (
  <AbsoluteFill
    style={{
      opacity: 1 - fade * 0.92,
      transform: `scale(${(1 + fade * 0.05).toFixed(4)})`,
    }}
  >
    <ContextCompare
      state={MSG_STORY.state(time)}
      time={time}
      cursor={cursor}
    />
    <ClickCursor state={cursor} />
  </AbsoluteFill>
);

/** ② 策略编辑：从工具卡那块地方长到整屏 */
const EditorScene: React.FC<{p: number; time: number}> = ({p, time}) => (
  <AbsoluteFill
    style={{
      clipPath: `inset(${(1 - p) * 38}% ${(1 - p) * 30}% ${(1 - p) * 40}% ${(1 - p) * 26}%)`,
      background: COLOR.bg,
      display: 'flex',
      alignItems: 'center',
      justifyContent: 'center',
    }}
  >
    <PolicyEditor state={EDITOR_STORY.state(time)} time={time} />
  </AbsoluteFill>
);

/** ③ 裁决流水线：从左往右擦开 */
const PipeScene: React.FC<{p: number; time: number}> = ({p, time}) => {
  const run = POLICY_STORY.state(time).run;
  return (
    <AbsoluteFill
      style={{
        clipPath: `inset(0 ${(1 - p) * 100}% 0 0)`,
        background: COLOR.bg,
        display: 'flex',
        alignItems: 'center',
        justifyContent: 'center',
      }}
    >
      <div style={{width: 1500}}>
        {run ? <PolicyPipeline run={run} time={time} /> : null}
      </div>
    </AbsoluteFill>
  );
};

// ---------------------------------------------------------------- 主体

export const ToolMorphReal: React.FC = () => {
  const frame = useCurrentFrame();
  const cursor = useClickCursor(CLICKS, {x: 1540, y: 830});

  // ① → ②：卡片那块地方张开成整屏
  const openB = interpolate(frame, [A_END - 46, A_END + 14], [0, 1], {
    ...CLAMP,
    easing: MORPH,
  });
  // ② → ③：横向擦开
  const openC = interpolate(frame, [B_END - 30, B_END + 16], [0, 1], {
    ...CLAMP,
    easing: MORPH,
  });

  const back = frame >= C_END;

  return (
    <AbsoluteFill id={CANVAS_ID} style={{backgroundColor: COLOR.bg, fontFamily: FONT.family}}>
      <Sfx />

      {/* ① 消息。到了第 4 段由新的一层接管，这一层就不再露头 */}
      {!back ? <MsgScene time={frame} fade={openB} cursor={cursor} /> : null}

      {/* ② 策略编辑 */}
      {frame >= A_END - 46 && frame < C_END ? (
        <div style={{position: 'absolute', inset: 0, opacity: 1 - openC}}>
          <EditorScene p={openB} time={Math.max(0, frame - A_END)} />
        </div>
      ) : null}

      {/* ③ 流水线 */}
      {frame >= B_END - 30 ? <PipeScene p={openC} time={30 + Math.max(0, frame - B_END)} /> : null}

      {/* ④ 硬切回消息：那条已经拒了 */}
      {back ? (
        <AbsoluteFill style={{backgroundColor: COLOR.bg}}>
          <ContextCompare state={MSG_STORY.state(300)} time={300} />
        </AbsoluteFill>
      ) : null}

      {/* 字幕：这段是手写分段，不是 story，直接用 text */}
      <SceneCaption text={caption(frame)} />
    </AbsoluteFill>
  );
};
