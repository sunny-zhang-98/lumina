// 业务系统的一个窗口：顶栏 + 表单 + 自己的审核框。
//
// FrontendBridge 把 OA / ERP / CRM 并排成一条横带，每一格都是它。
// 这里不认识具体系统，只认 App 这份数据。

import React from 'react';
import {COLOR, FONT} from '../theme';
import type {App, Review} from './bridgeActions';

const rgba = (hex: string, a: number) => {
  const n = parseInt(hex.slice(1), 16);
  return `rgba(${(n >> 16) & 255}, ${(n >> 8) & 255}, ${n & 255}, ${a})`;
};

export const BridgeWindow: React.FC<{
  app: App;
  accent: string;
  /** 已经落了几个字段 */
  filled: number;
  /** AI 传进来的参数，按字段顺序 */
  args: string[];
  review?: Review;
  /** 审核框 / 结果条的淡入 */
  reviewIn: number;
  /** 正在落值：当前那个字段要亮着 */
  filling: boolean;
}> = ({app, accent, filled, args, review, reviewIn, filling}) => (
  <div
    style={{
      position: 'relative',
      width: '100%',
      height: '100%',
      display: 'flex',
      flexDirection: 'column',
      background: COLOR.bgSoft,
      border: `1.5px solid ${COLOR.border}`,
      borderRadius: 14,
      overflow: 'hidden',
    }}
  >
    {/* 顶栏 */}
    <div
      style={{
        height: 56,
        flexShrink: 0,
        display: 'flex',
        alignItems: 'center',
        gap: 14,
        padding: '0 24px',
        borderBottom: `1px solid ${COLOR.border}`,
        background: '#141821',
      }}
    >
      <span style={{width: 8, height: 8, borderRadius: 999, background: accent}} />
      <span style={{fontSize: 19, fontWeight: 600, color: COLOR.text}}>
        {app.name}
      </span>
      <span style={{fontSize: 13, color: COLOR.textFaint}}>{app.desc}</span>
      <span
        style={{
          marginLeft: 'auto',
          fontFamily: FONT.mono,
          fontSize: 12,
          color: COLOR.textFaint,
        }}
      >
        当前登录 · wang
      </span>
    </div>

    {/* 表单 */}
    <div
      style={{
        flex: 1,
        padding: '22px 24px',
        display: 'flex',
        flexDirection: 'column',
        gap: 14,
      }}
    >
      {app.fields.map((f, i) => {
        const has = i < filled;
        const act = filling && i === filled;
        return (
          <div key={f.label}>
            <div style={{fontSize: 12, color: COLOR.textFaint, marginBottom: 6}}>
              {f.label}
            </div>
            <div
              style={{
                height: 40,
                display: 'flex',
                alignItems: 'center',
                gap: 10,
                padding: '0 14px',
                borderRadius: 8,
                background: act ? rgba(accent, 0.1) : '#10131A',
                border: `1px solid ${
                  act ? rgba(accent, 0.7) : has ? rgba(accent, 0.3) : COLOR.border
                }`,
              }}
            >
              <span
                style={{
                  flex: 1,
                  fontSize: 15,
                  color: has ? COLOR.text : COLOR.textFaint,
                }}
              >
                {has ? args[i] ?? f.value : f.hint}
              </span>
              {f.kind === 'select' ? (
                <span style={{fontSize: 11, color: COLOR.textFaint}}>▾</span>
              ) : null}
            </div>
          </div>
        );
      })}
    </div>

    {/* 结果条 */}
    {review === 'done' || review === 'cancel' ? (
      <div
        style={{
          margin: '0 24px 12px',
          padding: '12px 16px',
          borderRadius: 8,
          fontSize: 14,
          color: review === 'done' ? COLOR.accentGreen : COLOR.textDim,
          background: review === 'done' ? rgba(COLOR.accentGreen, 0.12) : '#10131A',
          border: `1px solid ${
            review === 'done' ? rgba(COLOR.accentGreen, 0.4) : COLOR.border
          }`,
          opacity: reviewIn,
        }}
      >
        {review === 'done' ? app.done : '已取消，表单没有改动'}
      </div>
    ) : null}

    {/* 底部按钮 */}
    <div
      style={{
        height: 64,
        flexShrink: 0,
        display: 'flex',
        alignItems: 'center',
        justifyContent: 'flex-end',
        gap: 12,
        padding: '0 24px',
        borderTop: `1px solid ${COLOR.border}`,
      }}
    >
      <div
        style={{
          padding: '9px 22px',
          borderRadius: 8,
          fontSize: 14,
          color: COLOR.textDim,
          border: `1px solid ${COLOR.border}`,
        }}
      >
        取消
      </div>
      <div
        style={{
          padding: '9px 22px',
          borderRadius: 8,
          fontSize: 14,
          color: '#0B0D12',
          fontWeight: 600,
          background: accent,
        }}
      >
        {app.submit}
      </div>
    </div>

    {/* 业务系统自己的审核框 */}
    {review === 'ask' ? (
      <div
        style={{
          position: 'absolute',
          inset: 0,
          display: 'flex',
          alignItems: 'center',
          justifyContent: 'center',
          background: 'rgba(6,8,12,0.62)',
          opacity: reviewIn,
        }}
      >
        <div
          style={{
            width: 560,
            padding: 26,
            borderRadius: 14,
            background: COLOR.panel,
            border: `1.5px solid ${rgba(accent, 0.5)}`,
            boxShadow: '0 24px 60px rgba(0,0,0,0.5)',
          }}
        >
          <div style={{fontSize: 20, fontWeight: 700, color: COLOR.text}}>
            确认{app.submit}？
          </div>
          <div style={{marginTop: 6, fontSize: 13, color: COLOR.textFaint}}>
            这是 {app.name} 自己的审核界面 —— AI 的请求在这里变成一次人类确认
          </div>
          <div
            style={{
              marginTop: 18,
              display: 'flex',
              flexDirection: 'column',
              gap: 8,
            }}
          >
            {app.fields.map((f, i) => (
              <div
                key={f.label}
                style={{
                  display: 'flex',
                  alignItems: 'baseline',
                  gap: 12,
                  paddingBottom: 8,
                  borderBottom: `1px solid ${COLOR.border}`,
                }}
              >
                <span style={{width: 92, fontSize: 13, color: COLOR.textFaint}}>
                  {f.label}
                </span>
                <span style={{fontSize: 14, color: COLOR.text}}>
                  {args[i] ?? f.value}
                </span>
              </div>
            ))}
          </div>
          <div
            style={{
              marginTop: 20,
              display: 'flex',
              justifyContent: 'flex-end',
              gap: 10,
            }}
          >
            <div
              style={{
                padding: '8px 20px',
                borderRadius: 8,
                fontSize: 14,
                color: COLOR.textDim,
                border: `1px solid ${COLOR.border}`,
              }}
            >
              取消
            </div>
            <div
              style={{
                padding: '8px 20px',
                borderRadius: 8,
                fontSize: 14,
                fontWeight: 600,
                color: '#0B0D12',
                background: accent,
              }}
            >
              确认提交
            </div>
          </div>
        </div>
      </div>
    ) : null}
  </div>
);
