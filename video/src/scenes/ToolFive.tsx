import React from 'react';
import {AbsoluteFill, interpolate, useCurrentFrame} from 'remotion';
import {COLOR, EASE, FONT, SIZE} from '../theme';

// 07 工具五段
// 装置：一个工具块裂成五段，每段滑出并各自展开成小演示

const PARTS = [
  {
    key: 'preview',
    label: '预执行',
    color: COLOR.accentWarm,
    demo: 'diff',
  },
  {
    key: 'params_html',
    label: '参数渲染',
    color: COLOR.accent,
    demo: 'card',
  },
  {
    key: 'params_text',
    label: '单行摘要',
    color: COLOR.accentGreen,
    demo: 'line',
  },
  {
    key: 'result_html',
    label: '结果渲染',
    color: COLOR.accentPurple,
    demo: 'result',
  },
  {
    key: 'approval_mode',
    label: '审批归属',
    color: COLOR.accentRed,
    demo: 'approval',
  },
];

const DIFF_LINES = [
  {t: '-  let prompt = role.system_prompt;', c: COLOR.accentRed, bg: `${COLOR.accentRed}18`},
  {t: '+  let prompt = sop.prompt.layout;', c: COLOR.accentGreen, bg: `${COLOR.accentGreen}18`},
  {t: '-  let blocks = vec![prompt];', c: COLOR.accentRed, bg: `${COLOR.accentRed}18`},
];

export const ToolFive: React.FC = () => {
  const frame = useCurrentFrame();

  const headIn = interpolate(frame, [0, 18], [0, 1], {
    extrapolateLeft: 'clamp',
    extrapolateRight: 'clamp',
    easing: EASE.out,
  });

  // 整体工具块出现
  const blockIn = interpolate(frame, [14, 36], [0, 1], {
    extrapolateLeft: 'clamp',
    extrapolateRight: 'clamp',
    easing: EASE.out,
  });

  // 裂开
  const split = interpolate(frame, [42, 74], [0, 1], {
    extrapolateLeft: 'clamp',
    extrapolateRight: 'clamp',
    easing: EASE.inOut,
  });

  // 每段展开
  const expand = (i: number) =>
    interpolate(frame, [92 + i * 22, 92 + i * 22 + 24], [0, 1], {
      extrapolateLeft: 'clamp',
      extrapolateRight: 'clamp',
      easing: EASE.out,
    });

  const punch = interpolate(frame, [214, 240], [0, 1], {
    extrapolateLeft: 'clamp',
    extrapolateRight: 'clamp',
    easing: EASE.out,
  });

  const COL_W = 330;
  const GAP = 22;

  return (
    <AbsoluteFill
      style={{
        backgroundColor: COLOR.bg,
        fontFamily: FONT.family,
        padding: '58px 90px',
      }}
    >
      <div style={{opacity: headIn}}>
        <div
          style={{
            fontFamily: FONT.mono,
            fontSize: 16,
            letterSpacing: 4,
            color: COLOR.accent,
            marginBottom: 10,
          }}
        >
          07 · 工具
        </div>
        <div style={{fontSize: SIZE.h3, fontWeight: 700, color: COLOR.text}}>
          一个工具，不是两段，是五段
        </div>
      </div>

      {/* 裂开前的整块 */}
      <div
        style={{
          marginTop: 34,
          height: 64,
          width: 640,
          borderRadius: 12,
          border: `2px solid ${COLOR.accent}`,
          background: `${COLOR.accent}14`,
          display: 'flex',
          alignItems: 'center',
          justifyContent: 'center',
          fontFamily: FONT.mono,
          fontSize: 20,
          color: COLOR.accent,
          opacity: blockIn * (1 - split),
          transform: `scaleY(${1 - split * 0.6})`,
        }}
      >
        fs.edit_file
      </div>

      {/* 五段 */}
      <div
        style={{
          display: 'flex',
          gap: GAP,
          marginTop: split > 0 ? 30 : 0,
          transform: `translateY(${(1 - split) * -30}px)`,
        }}
      >
        {PARTS.map((p, i) => {
          const e = expand(i);
          return (
            <div
              key={p.key}
              style={{
                width: COL_W,
                opacity: interpolate(split, [0, 0.4], [0, 1], {
                  extrapolateLeft: 'clamp',
                  extrapolateRight: 'clamp',
                }),
                transform: `translateX(${(1 - split) * (i - 2) * -60}px)`,
              }}
            >
              {/* 段头 */}
              <div
                style={{
                  padding: '10px 14px',
                  borderRadius: 10,
                  border: `1.5px solid ${p.color}`,
                  background: `${p.color}18`,
                  marginBottom: 12,
                }}
              >
                <div
                  style={{
                    fontFamily: FONT.mono,
                    fontSize: 17,
                    color: p.color,
                    fontWeight: 600,
                  }}
                >
                  {p.key}
                </div>
                <div style={{fontSize: 14, color: COLOR.textDim, marginTop: 3}}>{p.label}</div>
              </div>

              {/* 演示区 */}
              <div
                style={{
                  height: 300,
                  borderRadius: 10,
                  border: `1px solid ${COLOR.border}`,
                  background: '#0F131B',
                  padding: 12,
                  opacity: e,
                  transform: `translateY(${(1 - e) * 14}px)`,
                  overflow: 'hidden',
                }}
              >
                {p.demo === 'diff' ? (
                  <div style={{fontFamily: FONT.mono, fontSize: 11.5, lineHeight: 1.6}}>
                    <div style={{color: COLOR.textFaint, marginBottom: 6}}>doc/sop.md</div>
                    {DIFF_LINES.map((l, k) => (
                      <div
                        key={k}
                        style={{
                          background: l.bg,
                          color: l.c,
                          padding: '2px 5px',
                          borderRadius: 3,
                          marginBottom: 3,
                          whiteSpace: 'nowrap',
                          overflow: 'hidden',
                          textOverflow: 'ellipsis',
                        }}
                      >
                        {l.t}
                      </div>
                    ))}
                    <div
                      style={{
                        marginTop: 10,
                        fontSize: 12,
                        color: COLOR.accentGreen,
                      }}
                    >
                      +1 −2
                    </div>
                  </div>
                ) : null}

                {p.demo === 'card' ? (
                  <div style={{fontSize: 13}}>
                    <div style={{color: COLOR.textFaint, marginBottom: 6, fontSize: 11}}>
                      对话里显示为
                    </div>
                    <div
                      style={{
                        border: `1px solid ${COLOR.border}`,
                        borderRadius: 8,
                        padding: 8,
                        background: COLOR.panel,
                      }}
                    >
                      <div style={{display: 'flex', gap: 6, alignItems: 'center'}}>
                        <span style={{color: COLOR.textFaint, fontSize: 11}}>路径</span>
                        <code
                          style={{
                            fontFamily: FONT.mono,
                            fontSize: 11,
                            background: '#1E2430',
                            padding: '1px 5px',
                            borderRadius: 3,
                            color: COLOR.text,
                          }}
                        >
                          doc/sop.md
                        </code>
                      </div>
                      <div
                        style={{
                          marginTop: 6,
                          fontFamily: FONT.mono,
                          fontSize: 10.5,
                          color: COLOR.textDim,
                          whiteSpace: 'pre-wrap',
                          lineHeight: 1.5,
                        }}
                      >
                        -  let prompt = role.system_prompt;{'()'}
                        {'\n'}+  let prompt = sop.prompt.layout;
                      </div>
                    </div>
                  </div>
                ) : null}

                {p.demo === 'line' ? (
                  <div>
                    <div style={{color: COLOR.textFaint, marginBottom: 10, fontSize: 11}}>
                      卡片收起时只留一行
                    </div>
                    <div
                      style={{
                        fontFamily: FONT.mono,
                        fontSize: 12,
                        color: COLOR.textDim,
                        padding: '6px 8px',
                        borderRadius: 5,
                        background: COLOR.panel,
                        border: `1px solid ${COLOR.border}`,
                        whiteSpace: 'nowrap',
                        overflow: 'hidden',
                        textOverflow: 'ellipsis',
                      }}
                    >
                      edit doc/sop.md · −2 +1
                    </div>
                    <div
                      style={{
                        marginTop: 30,
                        fontSize: 12,
                        color: COLOR.textFaint,
                        lineHeight: 1.7,
                      }}
                    >
                      一句话 vs 完整参数
                      <br />
                      不展开也知道干了什么
                    </div>
                  </div>
                ) : null}

                {p.demo === 'result' ? (
                  <div style={{fontSize: 12}}>
                    <div style={{color: COLOR.textFaint, marginBottom: 8, fontSize: 11}}>
                      执行后渲染
                    </div>
                    <div
                      style={{
                        border: `1px solid ${COLOR.accentPurple}55`,
                        borderRadius: 7,
                        padding: 8,
                        background: `${COLOR.accentPurple}11`,
                      }}
                    >
                      <div style={{color: COLOR.accentGreen, fontSize: 11.5}}>
                        ✓ 已写入 doc/sop.md
                      </div>
                      <div style={{color: COLOR.textDim, marginTop: 4, fontSize: 11}}>
                        1 处替换，基线一致
                      </div>
                    </div>
                    <div style={{marginTop: 20, fontSize: 11.5, color: COLOR.textFaint, lineHeight: 1.6}}>
                      也可以返回沙箱 HTML 视图
                      <br />
                      （插件提供的富渲染）
                    </div>
                  </div>
                ) : null}

                {p.demo === 'approval' ? (
                  <div style={{fontSize: 12}}>
                    <div style={{color: COLOR.textFaint, marginBottom: 8, fontSize: 11}}>
                      谁来审
                    </div>
                    <div
                      style={{
                        padding: '7px 9px',
                        borderRadius: 6,
                        border: `1px solid ${COLOR.accent}66`,
                        background: `${COLOR.accent}14`,
                        marginBottom: 8,
                      }}
                    >
                      <div style={{color: COLOR.accent, fontFamily: FONT.mono, fontSize: 11}}>
                        Host
                      </div>
                      <div style={{color: COLOR.textDim, fontSize: 10.5, marginTop: 2}}>
                        Agent 弹卡片
                      </div>
                    </div>
                    <div
                      style={{
                        padding: '7px 9px',
                        borderRadius: 6,
                        border: `1px solid ${COLOR.border}`,
                        background: COLOR.panel,
                      }}
                    >
                      <div
                        style={{
                          color: COLOR.accentWarm,
                          fontFamily: FONT.mono,
                          fontSize: 11,
                        }}
                      >
                        Plugin
                      </div>
                      <div style={{color: COLOR.textDim, fontSize: 10.5, marginTop: 2}}>
                        工具自己做审批
                      </div>
                    </div>
                  </div>
                ) : null}
              </div>
            </div>
          );
        })}
      </div>

      <div
        style={{
          position: 'absolute',
          bottom: 54,
          width: '100%',
          left: 0,
          textAlign: 'center',
          opacity: punch,
          fontSize: 21,
          color: COLOR.textDim,
        }}
      >
        参数、执行、预览、渲染、审批 —— 一个工具该说清楚的，全在这五段里
      </div>
    </AbsoluteFill>
  );
};
