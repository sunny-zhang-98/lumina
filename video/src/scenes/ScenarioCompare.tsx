import React from 'react';
import {AbsoluteFill, interpolate, useCurrentFrame} from 'remotion';
import {Bubble, RoleTag} from '../components/kit';
import {COLOR, EASE, FONT, SIZE} from '../theme';

// 04 场景对比
// 装置：上半 = 传统一次问完（三个诉求塞进一条指令，回复糊成一团）
//      下半 = 三个指令节点串成流（摘要1→回复→摘要2→回复→摘要3→回复）
// 左侧数字对比：一次做几件事的质量 vs 每段都做透

const SINGLE = {
  prompt:
    '摘要：1. 说清这轮做了什么 2. 说清决策理由 3. 说清下一步待办 4. 顺便口语化解释一遍',
  reply:
    '好的，本轮我们完成了 SOP 六节点的梳理，其中包括用户对话、场景、模式切换、指令、工具、清理六类，同时解释了 scene 与 switch_mode 分离的原因是因为「想分一段」和「想换权限」是两件事，另外 prune 只标不删，最后我建议下一步写 flow 层的单测，并且我会用比较口语的方式再讲一遍，就是我们把这一堆东西拆开了，每一块都能单独看……',
};

const CHAIN = [
  {cmd: '摘要', out: '本轮梳理了 SOP 六类节点，确认 scene 与 switch_mode 应分开。'},
  {cmd: '口语化', out: '就是把「分段」和「改权限」拆成两件事，各干各的，不互相绑架。'},
  {cmd: '说清怎么改', out: '要动 flow/executor 里 scene 的写库位置，影响 2 个执行器。要不要现在动手？'},
];

export const ScenarioCompare: React.FC = () => {
  const frame = useCurrentFrame();

  const topIn = interpolate(frame, [0, 20], [0, 1], {
    extrapolateLeft: 'clamp',
    extrapolateRight: 'clamp',
    easing: EASE.out,
  });

  // 单条指令的回复：像一团越来越长的糊
  const replyLen = interpolate(frame, [30, 90], [0, 1], {
    extrapolateLeft: 'clamp',
    extrapolateRight: 'clamp',
  });

  // 下半：三个节点逐个点亮
  const chainStart = 100;
  const stepP = (i: number) =>
    interpolate(frame, [chainStart + i * 34, chainStart + i * 34 + 20], [0, 1], {
      extrapolateLeft: 'clamp',
      extrapolateRight: 'clamp',
      easing: EASE.out,
    });

  const bottomIn = interpolate(frame, [92, 112], [0, 1], {
    extrapolateLeft: 'clamp',
    extrapolateRight: 'clamp',
    easing: EASE.out,
  });

  const verdict = interpolate(frame, [230, 258], [0, 1], {
    extrapolateLeft: 'clamp',
    extrapolateRight: 'clamp',
    easing: EASE.out,
  });

  return (
    <AbsoluteFill
      style={{
        backgroundColor: COLOR.bg,
        fontFamily: FONT.family,
        padding: '56px 100px',
      }}
    >
      <div style={{opacity: topIn, display: 'flex', alignItems: 'baseline', gap: 20}}>
        <div
          style={{
            fontFamily: FONT.mono,
            fontSize: 16,
            letterSpacing: 4,
            color: COLOR.accent,
          }}
        >
          03 · 场景对比
        </div>
        <div style={{fontSize: SIZE.h3, fontWeight: 700, color: COLOR.text}}>
          同一条摘要，两种做法
        </div>
      </div>

      {/* 上半：传统做法 */}
      <div style={{marginTop: 26, opacity: topIn}}>
        <div style={{display: 'flex', alignItems: 'center', gap: 12, marginBottom: 10}}>
          <div
            style={{
              fontFamily: FONT.mono,
              fontSize: 14,
              color: COLOR.accentRed,
              padding: '3px 10px',
              borderRadius: 5,
              background: `${COLOR.accentRed}22`,
              border: `1px solid ${COLOR.accentRed}55`,
            }}
          >
            传统 · 一次问完
          </div>
          <div style={{fontSize: 16, color: COLOR.textFaint}}>
            一条指令塞四个诉求
          </div>
        </div>

        <div style={{display: 'flex', gap: 24, alignItems: 'flex-start'}}>
          <Bubble role="user" width={520} style={{fontFamily: FONT.mono, fontSize: 17}}>
            <RoleTag color={COLOR.accentWarm}>you</RoleTag>
            {SINGLE.prompt}
          </Bubble>

          <div style={{fontSize: 26, color: COLOR.textFaint, paddingTop: 20}}>→</div>

          <div style={{flex: 1, maxHeight: 190, overflow: 'hidden'}}>
            <Bubble role="assistant" width="100%" style={{fontSize: 17, lineHeight: 1.7}}>
              <RoleTag color={COLOR.accentRed}>assistant</RoleTag>
              <div style={{opacity: 1}}>
                {SINGLE.reply.slice(0, Math.floor(SINGLE.reply.length * replyLen))}
                <span style={{opacity: replyLen < 1 ? 1 : 0, color: COLOR.accentRed}}>▌</span>
              </div>
            </Bubble>

            {/* 糊成一团的标记 */}
            {replyLen >= 1 ? (
              <div
                style={{
                  marginTop: 10,
                  display: 'flex',
                  gap: 10,
                  opacity: interpolate(frame, [90, 108], [0, 1], {
                    extrapolateLeft: 'clamp',
                    extrapolateRight: 'clamp',
                  }),
                }}
              >
                {['摘要没做透', '口语化夹生', '下一步含糊'].map((t) => (
                  <div
                    key={t}
                    style={{
                      fontSize: 14,
                      color: COLOR.accentRed,
                      padding: '3px 9px',
                      borderRadius: 5,
                      background: `${COLOR.accentRed}18`,
                      border: `1px dashed ${COLOR.accentRed}66`,
                    }}
                  >
                    ✕ {t}
                  </div>
                ))}
              </div>
            ) : null}
          </div>
        </div>
      </div>

      {/* 分隔线 */}
      <div
        style={{
          height: 1,
          background: `linear-gradient(90deg, transparent, ${COLOR.border}, transparent)`,
          margin: '22px 0',
          opacity: bottomIn,
        }}
      />

      {/* 下半：三个指令节点串成流 */}
      <div style={{opacity: bottomIn}}>
        <div style={{display: 'flex', alignItems: 'center', gap: 12, marginBottom: 14}}>
          <div
            style={{
              fontFamily: FONT.mono,
              fontSize: 14,
              color: COLOR.accentGreen,
              padding: '3px 10px',
              borderRadius: 5,
              background: `${COLOR.accentGreen}22`,
              border: `1px solid ${COLOR.accentGreen}55`,
            }}
          >
            Lumina · 指令节点串成流
          </div>
          <div style={{fontSize: 16, color: COLOR.textFaint}}>
            每段都跑满一轮，逐段做透
          </div>
        </div>

        <div style={{display: 'flex', alignItems: 'stretch', gap: 0}}>
          {CHAIN.map((c, i) => {
            const p = stepP(i);
            return (
              <React.Fragment key={c.cmd}>
                {i > 0 ? (
                  <div
                    style={{
                      width: 44,
                      display: 'flex',
                      alignItems: 'center',
                      justifyContent: 'center',
                      opacity: p,
                    }}
                  >
                    <svg width={44} height={14}>
                      <line
                        x1={0}
                        y1={7}
                        x2={44 * p}
                        y2={7}
                        stroke={COLOR.accentGreen}
                        strokeWidth={1.5}
                      />
                      <polygon
                        points={`${38 * p},3 ${44 * p},7 ${38 * p},11`}
                        fill={COLOR.accentGreen}
                        opacity={p > 0.9 ? 1 : 0}
                      />
                    </svg>
                  </div>
                ) : null}

                <div
                  style={{
                    width: 470,
                    opacity: 0.3 + p * 0.7,
                    transform: `translateY(${(1 - p) * 10}px)`,
                  }}
                >
                  {/* 指令节点 */}
                  <div
                    style={{
                      display: 'flex',
                      alignItems: 'center',
                      gap: 8,
                      marginBottom: 8,
                    }}
                  >
                    <div
                      style={{
                        fontSize: 13,
                        fontFamily: FONT.mono,
                        color: COLOR.accentGreen,
                        letterSpacing: 1,
                      }}
                    >
                      send_command
                    </div>
                    <div
                      style={{
                        width: 1,
                        height: 12,
                        background: COLOR.border,
                      }}
                    />
                    <div style={{fontSize: 19, color: COLOR.text, fontWeight: 600}}>
                      {c.cmd}
                    </div>
                  </div>

                  {/* 这一轮的回复 */}
                  <Bubble
                    role="assistant"
                    width="100%"
                    style={{fontSize: 16, lineHeight: 1.65, padding: '10px 14px'}}
                  >
                    <div style={{opacity: p}}>{c.out}</div>
                  </Bubble>
                </div>
              </React.Fragment>
            );
          })}
        </div>

        {/* 收益标注 */}
        <div
          style={{
            marginTop: 16,
            display: 'flex',
            gap: 26,
            opacity: interpolate(frame, [200, 225], [0, 1], {
              extrapolateLeft: 'clamp',
              extrapolateRight: 'clamp',
            }),
          }}
        >
          {[
            {k: '每段都做透', c: COLOR.accentGreen},
            {k: '还能做得更多', c: COLOR.accent},
            {k: '过程可回收（配 prune）', c: COLOR.accentWarm},
          ].map((t) => (
            <div key={t.k} style={{fontSize: 16, color: t.c}}>
              · {t.k}
            </div>
          ))}
        </div>
      </div>

      {/* 落点 */}
      <div
        style={{
          marginTop: 20,
          opacity: verdict,
          fontSize: 21,
          color: COLOR.textDim,
          textAlign: 'center',
        }}
      >
        同一条摘要 —— 拆成三步，每步都是一整轮，都能单独做好
      </div>
    </AbsoluteFill>
  );
};
