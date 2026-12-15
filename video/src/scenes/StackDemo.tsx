import React from 'react';
import {
  AbsoluteFill,
  Easing,
  interpolate,
  interpolateColors,
  random,
  useCurrentFrame,
} from 'remotion';
import {COLOR, FONT} from '../theme';
import {ContextStack, type StackState} from '../components/ContextStack';
import {reduce, type StackAction} from '../components/contextStackActions';
import {makeStory} from '../story';

// 第 2 镜：同一段对话，换成块来看。
//
// 块的高度 = 它占了多少上下文（见 ContextStack.heightOf）——
// 不写「8.6k tokens」让人自己算，让「调查那一大块」的面积说话。
// 六块的数据直接取自第 1 镜：观众得认出这是刚看完的那段对话。
//
// 六块各自决定去留：保留原文 / 不进上下文 / 压成一行。
// 最后想开始开发，装不下了——只能全压成一段概要点，压的时候掉几个词出来。

/** 压缩时碎掉、飞散的东西：被概括掉的那些「说清楚」的部分 */
const CRUMBS = [
  '规矩',
  '前提',
  '约束',
  '例外',
  '否决理由',
  '边界口径',
  '输出格式',
  '踩过的坑',
];

const STORY = makeStory<StackState, StackAction>({blocks: []}, reduce, [
  {
    dur: 18,
    action: {
      type: 'add',
      block: {id: 'sys', label: '系统提示词', meta: '规矩、前提、输出格式', tokens: 2.4, value: '规矩与前提'},
    },
  },
  {
    dur: 18,
    action: {
      type: 'add',
      block: {id: 'need', label: '说需求', meta: '1 轮', tokens: 0.4, value: '目标与边界'},
    },
  },
  {
    dur: 18,
    action: {
      type: 'add',
      block: {id: 'probe', label: '调查项目', meta: '137 次工具调用', tokens: 51.6, value: '事实依据'},
    },
  },
  {
    dur: 18,
    action: {
      type: 'add',
      block: {id: 'plan', label: '定方案', meta: '4 轮', tokens: 6.9, value: '方向与取舍'},
    },
  },
  {
    dur: 18,
    action: {
      type: 'add',
      block: {
        id: 'ask',
        label: '边界问答',
        meta: '3 轮：存哪 / 后端 / 只做前端',
        tokens: 1.1,
        value: '澄清前提',
      },
    },
  },
  {
    dur: 18,
    action: {
      type: 'add',
      block: {id: 'final', label: '最终方案', meta: '1 轮 · 四条', tokens: 0.9, value: '最终结论'},
    },
  },
  {
    dur: 18,
    action: {
      type: 'add',
      block: {id: 'build', label: '开始开发', meta: '进行中', tokens: 0.2, value: '当前任务'},
    },
  },

  // ── 想开始开发：塞不进去了。先红框，再摇，HUD 跟着一起上来
  {
    dur: 110,
    action: {type: 'flag', id: 'build', note: '超出上限'},
  },
  {
    dur: 170,
    action: {type: 'swing', id: 'build'},
  },
  {
    dur: 90,
    action: {type: 'drop', ids: ['build']},
  },
  // ── 只能把前面所有东西压成一段概要点
  {
    dur: 60,
    action: {
      type: 'compress',
      ids: ['sys', 'need', 'probe', 'plan', 'ask', 'final'],
      doc: {
        id: 'doc1',
        label: '压缩文档',
        meta: '6 块 → 1 段概要点',
        tokens: 2.8,
        value: '只剩概要点',
      },
    },
  },
  {dur: 340},
]);

export const STACK_DEMO_FRAMES = STORY.frames;

export const StackDemo: React.FC = () => {
  const frame = useCurrentFrame();
  const state = STORY.state(frame);

  // 当前到底占了多少：被压掉的算 0，被简写的按 30% 算
  const total = state.blocks.reduce((n, b) => {
    if (b.deadFrame !== undefined && frame >= b.deadFrame) return n;
    if (b.mark && frame >= b.mark.at) {
      if (b.mark.kind === 'exclude') return n;
      if (b.mark.kind === 'brief') return n + (b.tokens ?? 0) * 0.3;
    }
    return n + (b.tokens ?? 0);
  }, 0);

  // 「开始开发」退场那一刻起，把「上下文」推到画面正中；压缩开始就缩回去
  const build = state.blocks.find((b) => b.id === 'build');
  const doc = state.blocks.find((b) => b.kind === 'doc');

  // 这两个时间点要等动作真发生才有；没到之前一律按 0 处理，
  // 别拿 Infinity 去喂 interpolate —— inputRange 里不能有非有限数。
  const zoomAt = build?.deadFrame;
  const collapseAt = doc?.bornFrame;
  const ready = zoomAt !== undefined && collapseAt !== undefined;

  const span = ready ? Math.max(1, collapseAt! - zoomAt!) : 1;
  const q = ready
    ? Math.min(1, Math.max(0, (frame - zoomAt!) / span))
    : 0;
  const grow = interpolate(q, [0, 0.42, 1], [0.26, 1, 0.26]);
  const zoomAlpha = interpolate(q, [0, 0.05, 0.9, 1], [0, 1, 1, 0]);
  const zoomSize = Math.round(74 + 130 * grow);

  // HUD 两个时间点：先是上下文变大，之后才是余额往下掉。
  // 这两步各自占一段独立的帧，互不覆盖——先看清占用涨上去，再看到钱烧掉。
  const overAt = build?.swingAt;
  const overOut = build?.deadFrame;
  const overT = overAt === undefined ? -1 : frame - overAt;

  const growDur = 46; // 上下文变大这段
  const gapDur = 24; // 停一下，让涨幅落地
  const payStart = growDur + gapDur; // 余额从这帧开始掉
  const payDur = 56;

  // HUD 自己演完就撤，不等块退场——两件事不叠在一起
  const hudDur = 146; // 出来 12 + 涨 46 + 停 24 + 掉 56 + 淡出 8
  const hudOut = overAt === undefined ? undefined : overAt + hudDur;

  const overAlpha =
    overT < 0
      ? 0
      : hudOut === undefined
        ? 1
        : interpolate(overT, [hudDur - 8, hudDur], [1, 0], {
            extrapolateLeft: 'clamp',
            extrapolateRight: 'clamp',
          });

  // 第一步：占用从 63.5k 涨到 92.6k，只演「变大」
  const growP = interpolate(overT, [0, growDur], [0, 1], {
    easing: Easing.out(Easing.cubic),
    extrapolateLeft: 'clamp',
    extrapolateRight: 'clamp',
  });
  const ctxK = 63.5 + (92.6 - 63.5) * growP;

  // 第二步：余额才开始掉。这一段时间里上下文那行不动
  const payP = interpolate(overT, [payStart, payStart + payDur], [0, 1], {
    easing: Easing.out(Easing.quad),
    extrapolateLeft: 'clamp',
    extrapolateRight: 'clamp',
  });
  const wallet = 2.84 - (2.84 - 0.04) * payP;
  const paying = overT >= payStart;

  // 背景压暗：跟着 HUD 的寿命走，HUD 一撤就提亮，块退场时画面已经是亮的。
  const dim =
    overAt === undefined
      ? 0
      : interpolate(
          overT,
          [0, 20, hudDur - 8, hudDur],
          [0, 0.72, 0.72, 0],
          {extrapolateLeft: 'clamp', extrapolateRight: 'clamp'},
        );

  return (
    <AbsoluteFill
      style={{
        backgroundColor: COLOR.bg,
        fontFamily: FONT.family,
        color: COLOR.text,
        padding: '32px 82px',
        boxSizing: 'border-box',
        display: 'flex',
        flexDirection: 'column',
      }}
    >
      {/* 背景压暗：只盖块这一层，HUD 和压缩动画要亮在上面 */}
      <AbsoluteFill
        style={{
          background: '#000',
          opacity: dim,
          zIndex: 5,
          pointerEvents: 'none',
        }}
      />

      {/* 浮层：大字 + 压缩时碎掉的那些东西。要压在块上面，得自己抬 zIndex */}
      <div style={{position: 'absolute', inset: 0, zIndex: 10, pointerEvents: 'none'}}>
        {/* HUD：上下文冲顶 + 余额掉光，和「开始开发」一起出现 */}
        {overAlpha > 0.01 ? (
          <div
            style={{
              position: 'absolute',
              left: '50%',
              top: '50%',
              transform: 'translate(-50%, -50%)',
              width: 520,
              padding: '28px 32px',
              borderRadius: 18,
              background: '#12151C',
              border: `1px solid ${COLOR.border}`,
              boxShadow: '0 32px 80px rgba(0,0,0,0.8)',
              zIndex: 20,
              opacity: overAlpha,
            }}
          >
            {/* 第一步：上下文往上涨 */}
            <div
              style={{
                display: 'flex',
                justifyContent: 'space-between',
                alignItems: 'baseline',
                fontSize: 30,
                color: COLOR.textDim,
              }}
            >
              <span>上下文</span>
              <span
                style={{
                  fontFamily: FONT.mono,
                  fontSize: 38,
                  color: COLOR.accent,
                }}
              >
                {ctxK.toFixed(1)}k
              </span>
            </div>

            <div
              style={{
                position: 'relative',
                height: 14,
                marginTop: 12,
                borderRadius: 7,
                background: COLOR.panel,
                overflow: 'hidden',
              }}
            >
              <div
                style={{
                  width: `${(ctxK / 64) * 100}%`,
                  height: '100%',
                  background: COLOR.accent,
                }}
              />
            </div>

            {/* 第二步才轮到余额：它掉的时候上面那行是定住的 */}
            <div
              style={{
                marginTop: 26,
                display: 'flex',
                justifyContent: 'space-between',
                alignItems: 'baseline',
                fontSize: 30,
                color: COLOR.textDim,
                opacity: paying ? 1 : 0.35,
              }}
            >
              <span>余额</span>
              <span
                style={{
                  fontFamily: FONT.mono,
                  fontSize: 40,
                  color: paying && wallet < 0.5 ? COLOR.accentRed : COLOR.text,
                }}
              >
                ${wallet.toFixed(2)}
              </span>
            </div>
          </div>
        ) : null}

        {zoomAlpha > 0.01 ? (
          <div
            style={{
              position: 'absolute',
              inset: 0,
              display: 'flex',
              alignItems: 'center',
              justifyContent: 'center',
              opacity: zoomAlpha,
            }}
          >
            <div
              style={{
                fontSize: zoomSize,
                fontWeight: 700,
                letterSpacing: 8,
                color: COLOR.text,
              }}
            >
              上下文
            </div>
          </div>
        ) : null}

        {/* 全部压成一条：一道线从中间张开，六块是被它一次性压平的 */}
        {(() => {
          const t = collapseAt === undefined ? -1 : frame - collapseAt;
          if (t < 0 || t > 44) return null;
          const w = interpolate(t, [0, 20, 44], [0, 1560, 1560]);
          const o = interpolate(t, [0, 8, 28, 44], [0, 1, 1, 0]);
          return (
            <div
              style={{
                position: 'absolute',
                left: 878 - w / 2,
                top: 508,
                width: w,
                height: 3,
                borderRadius: 2,
                background: COLOR.accent,
                opacity: o,
                boxShadow: `0 0 30px ${COLOR.accent}`,
              }}
            />
          );
        })()}

        {/* 压缩时碎出来的词：一个一个挨着碎，每个都从中间裂成两半飞走 */}
        {CRUMBS.map((word, i) => {
          // 一个词走完三段共 78 帧：出现 12 / 裂开 18 / 飞散 48
          // 词与词错开 34 帧，8 个词总长 7×34 + 78 = 316 帧
          const t = collapseAt === undefined ? -1 : frame - collapseAt - i * 34;
          if (t < 0 || t > 78) return null;

          // 第一段：淡入 + 从 0.8 涨到 1，先让人看清这个字
          const appear = interpolate(t, [0, 12], [0, 1], {
            easing: Easing.out(Easing.quad),
            extrapolateLeft: 'clamp',
            extrapolateRight: 'clamp',
          });
          // 第二段：从贴合处裂开
          const split = interpolate(t, [12, 30], [0, 1], {
            easing: Easing.inOut(Easing.quad),
            extrapolateLeft: 'clamp',
            extrapolateRight: 'clamp',
          });
          // 第三段：飞散
          const fly = interpolate(t, [30, 78], [0, 1], {
            easing: Easing.in(Easing.quad),
            extrapolateLeft: 'clamp',
            extrapolateRight: 'clamp',
          });

          const fade = interpolate(t, [0, 10, 62, 78], [0, 1, 1, 0], {
            extrapolateLeft: 'clamp',
            extrapolateRight: 'clamp',
          });
          const rot = (random(`r-${i}`) - 0.5) * 30 * fly;
          // 方向还是均分 8 份，只是加点扰动，别看着像排好队飞
          const angle =
            (i / CRUMBS.length) * Math.PI * 2 +
            0.4 +
            (random(`a-${i}`) - 0.5) * 0.5;
          const far = 220 + random(`d-${i}`) * 200 + (random(`e-${i}`) - 0.5) * 60;
          const dx = Math.cos(angle) * far * fly;
          const dy = Math.sin(angle) * far * 0.7 * fly - 60 * fly;

          // 起点微微偏一点，八个词不要都从同一个像素上冒出来
          const ox = (random(`x-${i}`) - 0.5) * 40;
          const oy = (random(`y-${i}`) - 0.5) * 28;

          // 两半：一半往左上、一半往右下，合起来就是被劈开的
          const halves = [
            {key: 'a', sign: -1, sx: -1, sy: -1},
            {key: 'b', sign: 1, sx: 1, sy: 1},
          ];

          return (
            <React.Fragment key={word}>
              {halves.map((h) => (
                <div
                  key={h.key}
                  style={{
                    position: 'absolute',
                    // 裂开时沿对角线各自让开，飞散时整体位移；起点带一点偏移
                    left: 878 + ox + h.sx * split * 40 + dx,
                    top: 508 + oy + h.sy * split * 26 + dy,
                    transform: `translate(-50%, -50%) rotate(${rot + h.sign * split * (14 + (random(`s-${i}`) - 0.5) * 6)}deg)`,
                    // 两半各裁掉自己那一侧，拼起来才是原来的字
                    clipPath: h.sign < 0
                      ? 'inset(0 50% 0 0)'
                      : 'inset(0 0 0 50%)',
                    transformOrigin: h.sign < 0 ? 'right center' : 'left center',
                    fontSize: Math.round(72 * (0.8 + 0.2 * appear) * (1 - 0.25 * fly)),
                    fontWeight: 700,
                    // 碎之前淡、裂开的瞬间最亮、飞走时又淡回去
                    color: interpolateColors(
                      t,
                      [0, 30, 78],
                      [
                        i % 2 ? '#5C2B2B' : '#5C4A2B',
                        i % 2 ? COLOR.accentRed : COLOR.accentWarm,
                        i % 2 ? '#3A1C1C' : '#3A2F1C',
                      ],
                    ),
                    opacity: fade,
                    whiteSpace: 'nowrap',
                  }}
                >
                  {word}
                </div>
              ))}
            </React.Fragment>
          );
        })}
      </div>

      {/* 块多了会超一屏：给个可视高度，整列自己往上滚 */}
      <div
        style={{
          flex: 1,
          display: 'flex',
          alignItems: 'center',
          justifyContent: 'center',
        }}
      >
        <ContextStack
          state={state}
          time={frame}
          width={1560}
          fontSize={52}
          maxHeight={944}
        />
      </div>

      {/* 底部：当前上下文占用合计。字被放大到中间时，这一行先退下去 */}
      <div
        style={{
          height: 72,
          display: 'flex',
          alignItems: 'baseline',
          gap: 18,
          opacity: 1 - Math.min(1, q * 6),
        }}
      >
        <div style={{fontSize: 40, color: COLOR.textFaint}}>上下文</div>
        <div style={{fontFamily: FONT.mono, fontSize: 54, color: COLOR.accent}}>
          {total.toFixed(1)}k
        </div>
      </div>
    </AbsoluteFill>
  );
};
