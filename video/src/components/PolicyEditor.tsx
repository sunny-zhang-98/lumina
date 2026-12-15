// 策略编辑窗：左栏三 tab / 候选 / 执行顺序链，右栏 Lua 脚本。
//
// 对应 DESIGN.md：
//   「你可以定义危险识别策略，比如 rm -rf，或者读取 .env」
//   「你也可以为放行的工具定义放行规则，比如执行构建，测试，或者只读」
// 定义 = 写一段 Lua。这个窗口就是把「定义」摊开给你看。
//
// 布局照 frontend/src/components/policy/SopPolicyDialog.vue。
// 组件只认 (state, time)：窗口淡入、列表逐条进场、代码行高亮，全按时差算。
//
// 颜色全部取自 theme.ts。

import React from 'react';
import {interpolate} from 'remotion';
import {COLOR, EASE, FONT} from '../theme';
import {KIND_COLOR, KIND_HINT, KIND_LABEL} from './policyKinds';
import type {EditorState, PolicyKind} from './policyKinds';
import {tokenize} from './codeColor';

const KINDS: PolicyKind[] = ['danger', 'blacklist', 'whitelist'];

const WIDTH = 1600;

const clamp01 = (v: number) => Math.min(1, Math.max(0, v));
const ease = (v: number) =>
  interpolate(clamp01(v), [0, 1], [0, 1], {easing: EASE.out});

const rgba = (hex: string, a: number) => {
  const n = parseInt(hex.slice(1), 16);
  return `rgba(${(n >> 16) & 255}, ${(n >> 8) & 255}, ${n & 255}, ${a})`;
};

const Btn: React.FC<{children: React.ReactNode; tone?: 'primary' | 'danger'}> = ({
  children,
  tone,
}) => {
  const c =
    tone === 'primary'
      ? COLOR.accent
      : tone === 'danger'
        ? COLOR.accentRed
        : COLOR.textDim;
  return (
    <div
      style={{
        padding: '9px 20px',
        borderRadius: 8,
        fontSize: 16,
        color: c,
        background: tone === 'primary' ? rgba(c, 0.14) : 'transparent',
        border: `1px solid ${rgba(c, 0.45)}`,
        whiteSpace: 'nowrap',
      }}
    >
      {children}
    </div>
  );
};

export const PolicyEditor: React.FC<{
  state: EditorState;
  time: number;
}> = ({state, time}) => {
  const {tool, tab, sel, policies, order, cursorLine, openAt} = state;
  const inP = openAt === undefined ? 1 : ease((time - openAt) / 16);
  const pool = policies.filter((p) => p.kind === tab);
  const selected = policies.find((p) => p.name === sel);
  const accent = KIND_COLOR[tab];

  return (
    <div
      style={{
        width: WIDTH,
        display: 'flex',
        flexDirection: 'column',
        background: COLOR.bgSoft,
        border: `1.5px solid ${COLOR.border}`,
        borderRadius: 18,
        overflow: 'hidden',
        opacity: inP,
        transform: `translateY(${Math.round((1 - inP) * 12)}px)`,
      }}
    >
      {/* 头部 */}
      <div style={{padding: '22px 30px', borderBottom: `1px solid ${COLOR.border}`}}>
        <div style={{display: 'flex', alignItems: 'baseline', gap: 12}}>
          <span style={{fontSize: 24, fontWeight: 700, color: COLOR.text}}>策略</span>
          <span style={{fontSize: 20, color: COLOR.textDim, fontFamily: FONT.mono}}>
            · {tool}
          </span>
        </div>
        <div style={{marginTop: 6, fontSize: 14, color: COLOR.textFaint}}>
          危险检测全局生效；黑名单 / 白名单按工具绑定。策略存在 sop.yaml 里，没有 id，用名字标识。
        </div>
      </div>

      <div style={{display: 'flex', gap: 32, padding: '24px 30px'}}>
        {/* 左栏 */}
        <div
          style={{
            width: 600,
            flexShrink: 0,
            display: 'flex',
            flexDirection: 'column',
            gap: 12,
          }}
        >
          {/* 三个 tab */}
          <div
            style={{
              display: 'flex',
              gap: 6,
              padding: 4,
              background: COLOR.bg,
              border: `1px solid ${COLOR.border}`,
              borderRadius: 10,
            }}
          >
            {KINDS.map((k) => {
              const on = tab === k;
              const c = KIND_COLOR[k];
              return (
                <div
                  key={k}
                  style={{
                    flex: 1,
                    textAlign: 'center',
                    padding: '8px 0',
                    borderRadius: 7,
                    fontSize: 16,
                    color: on ? c : COLOR.textDim,
                    background: on ? rgba(c, 0.16) : 'transparent',
                    border: `1px solid ${on ? rgba(c, 0.55) : 'transparent'}`,
                  }}
                >
                  {KIND_LABEL[k]}
                </div>
              );
            })}
          </div>

          <div style={{fontSize: 13, lineHeight: 1.5, color: COLOR.textFaint}}>
            {KIND_HINT[tab]}
          </div>

          {/* 候选列表 */}
          <div
            style={{
              minHeight: 156,
              display: 'flex',
              flexDirection: 'column',
              gap: 4,
            }}
          >
            {pool.map((p) => {
              const bIn = ease((time - p.bornFrame) / 14);
              const on = sel === p.name;
              return (
                <div
                  key={p.name}
                  style={{
                    display: 'flex',
                    alignItems: 'center',
                    justifyContent: 'space-between',
                    height: 50,
                    padding: '0 16px',
                    borderRadius: 8,
                    background: on ? rgba(accent, 0.12) : COLOR.bg,
                    border: `1px solid ${on ? rgba(accent, 0.5) : COLOR.border}`,
                    opacity: bIn,
                    transform: `translateX(${Math.round((1 - bIn) * -8)}px)`,
                  }}
                >
                  <span
                    style={{
                      fontFamily: FONT.mono,
                      fontSize: 17,
                      color: on ? COLOR.text : COLOR.textDim,
                    }}
                  >
                    {p.name}
                  </span>
                  {p.bound ? (
                    <span
                      style={{
                        fontSize: 12,
                        color: accent,
                        border: `1px solid ${rgba(accent, 0.45)}`,
                        borderRadius: 5,
                        padding: '2px 8px',
                      }}
                    >
                      已挂载
                    </span>
                  ) : null}
                </div>
              );
            })}
            {pool.length === 0 ? (
              <div style={{fontSize: 14, color: COLOR.textFaint, padding: '16px 4px'}}>
                这个工具还没有{KIND_LABEL[tab]}策略。
              </div>
            ) : null}
          </div>

          <div
            style={{
              height: 44,
              display: 'flex',
              alignItems: 'center',
              justifyContent: 'center',
              borderRadius: 8,
              fontSize: 15,
              color: COLOR.textDim,
              border: `1px dashed ${COLOR.border}`,
            }}
          >
            ＋ 新建{KIND_LABEL[tab]}策略
          </div>

          {/* 执行顺序：danger 不参与绑定，所以没有这一段 */}
          {tab !== 'danger' ? (
            <div>
              <div
                style={{
                  display: 'flex',
                  alignItems: 'baseline',
                  gap: 8,
                  marginBottom: 8,
                }}
              >
                <span style={{fontSize: 14, fontWeight: 600, color: COLOR.textDim}}>
                  执行顺序
                </span>
                <span style={{fontSize: 12, color: COLOR.textFaint}}>
                  {order.length} 条
                </span>
              </div>
              {order.length === 0 ? (
                <div style={{fontSize: 13, color: COLOR.textFaint}}>
                  这个工具没挂任何策略。
                </div>
              ) : (
                order.map((n, i) => {
                  const on = sel === n;
                  return (
                    <div
                      key={n}
                      style={{
                        display: 'flex',
                        alignItems: 'center',
                        gap: 12,
                        height: 40,
                        padding: '0 12px',
                        borderRadius: 7,
                        background: on ? rgba(accent, 0.08) : 'transparent',
                      }}
                    >
                      <span
                        style={{
                          width: 16,
                          fontFamily: FONT.mono,
                          fontSize: 12,
                          color: COLOR.textFaint,
                        }}
                      >
                        {i + 1}
                      </span>
                      <span
                        style={{
                          flex: 1,
                          fontFamily: FONT.mono,
                          fontSize: 15,
                          color: on ? COLOR.text : COLOR.textDim,
                        }}
                      >
                        {n}
                      </span>
                      <span style={{fontSize: 13, color: COLOR.textFaint}}>↑</span>
                      <span style={{fontSize: 13, color: COLOR.textFaint}}>↓</span>
                      <span style={{fontSize: 13, color: COLOR.textFaint}}>✕</span>
                    </div>
                  );
                })
              )}
            </div>
          ) : null}
        </div>

        {/* 右栏：脚本 */}
        <div style={{flex: 1, minWidth: 0, display: 'flex', flexDirection: 'column', gap: 16}}>
          {selected ? (
            <>
              <div style={{display: 'flex', alignItems: 'center', gap: 12}}>
                <span
                  style={{
                    fontFamily: FONT.mono,
                    fontSize: 22,
                    fontWeight: 600,
                    color: COLOR.text,
                  }}
                >
                  {selected.name}
                </span>
                <span
                  style={{
                    fontSize: 13,
                    color: KIND_COLOR[selected.kind],
                    border: `1px solid ${rgba(KIND_COLOR[selected.kind], 0.5)}`,
                    borderRadius: 6,
                    padding: '2px 10px',
                  }}
                >
                  {KIND_LABEL[selected.kind]}
                </span>
              </div>

              <div
                style={{
                  background: COLOR.surface2,
                  border: `1px solid ${COLOR.border}`,
                  borderRadius: 12,
                  padding: '14px 0',
                }}
              >
                {selected.script.map((line, i) => {
                  const on = cursorLine === i;
                  return (
                    <div
                      key={i}
                      style={{
                        display: 'flex',
                        alignItems: 'center',
                        gap: 16,
                        height: 32,
                        paddingRight: 20,
                        background: on ? rgba(COLOR.accent, 0.1) : 'transparent',
                        borderLeft: `2px solid ${on ? COLOR.accent : 'transparent'}`,
                      }}
                    >
                      <span
                        style={{
                          width: 40,
                          flexShrink: 0,
                          textAlign: 'right',
                          fontFamily: FONT.mono,
                          fontSize: 13,
                          color: on ? COLOR.accent : COLOR.textFaint,
                        }}
                      >
                        {i + 1}
                      </span>
                      <span
                        style={{
                          fontFamily: FONT.mono,
                          fontSize: 17,
                          whiteSpace: 'pre',
                        }}
                      >
                        {tokenize(line)}
                      </span>
                    </div>
                  );
                })}
              </div>

              <div style={{display: 'flex', gap: 12}}>
                <Btn tone="primary">
                  {selected.bound ? '从链里摘掉' : '挂到这个工具'}
                </Btn>
                <Btn>写入草稿</Btn>
                <Btn tone="danger">删除策略</Btn>
              </div>
            </>
          ) : (
            <div style={{fontSize: 15, color: COLOR.textFaint}}>
              左边选一个策略看脚本，或新建一个。
            </div>
          )}
        </div>
      </div>

      {/* 底部 */}
      <div
        style={{
          display: 'flex',
          alignItems: 'center',
          justifyContent: 'space-between',
          padding: '14px 30px',
          borderTop: `1px solid ${COLOR.border}`,
        }}
      >
        <span style={{fontSize: 13, color: COLOR.textFaint}}>
          改动只进画布草稿，点「保存」才写文件
        </span>
        <div style={{display: 'flex', gap: 10}}>
          <Btn>取消</Btn>
          <Btn tone="primary">确定</Btn>
        </div>
      </div>
    </div>
  );
};
