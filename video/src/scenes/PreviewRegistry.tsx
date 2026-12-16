// 预览 3/5：反向工具注册 —— MCP 是「Agent 去连服务」，我们是「服务连过来」。
//
// 上半：MCP 那条路 —— 你得自己搭一套 MCP 服务 + 鉴权权限，很麻烦。
// 下半：Lumina —— 每个前端标签页主动注册，前端能点的表单都包成工具，
//       不用改后端、不用写 MCP 服务。

import React from 'react';
import {useCurrentFrame} from 'remotion';
import {COLOR, FONT} from '../theme';
import {hexA, PreviewShell, ease} from '../components/PreviewShell';

export const PREVIEW_REGISTRY_FRAMES = 150;

const Arrow: React.FC<{x1: number; y: number; x2: number; c: string}> = ({x1, y, x2, c}) => (
  <g>
    <path d={`M ${x1} ${y} L ${x2} ${y}`} stroke={c} strokeWidth={2.5} />
    <path
      d={`M ${x2 - 13} ${y - 8} L ${x2} ${y} L ${x2 - 13} ${y + 8}`}
      fill="none"
      stroke={c}
      strokeWidth={2.5}
    />
  </g>
);

const RegDiagram: React.FC<{d: number}> = ({d}) => {
  const p1 = ease(d / 16);
  const p2 = ease((d - 34) / 18);
  const p3 = ease((d - 62) / 18);
  const p4 = ease((d - 88) / 18);

  const Box: React.FC<{
    x: number;
    y: number;
    w: number;
    label: string;
    c?: string;
    fill?: string;
  }> = ({x, y, w, label, c = COLOR.border, fill = COLOR.panel}) => (
    <g>
      <rect x={x} y={y} width={w} height={64} rx={10} fill={fill} stroke={c} />
      <text
        x={x + w / 2}
        y={y + 41}
        textAnchor="middle"
        fontFamily={FONT.family}
        fontSize={21}
        fill={COLOR.text}
      >
        {label}
      </text>
    </g>
  );

  return (
    <svg width={860} height={470}>
      {/* 上：MCP */}
      <g opacity={p1}>
        <text x={48} y={50} fontFamily={FONT.mono} fontSize={19} fill={COLOR.textFaint}>
          MCP
        </text>
        <Box x={48} y={64} w={150} label="Agent" />
        <Arrow x1={212} y={96} x2={410} c={COLOR.textFaint} />
        <text
          x={311}
          y={84}
          textAnchor="middle"
          fontFamily={FONT.family}
          fontSize={18}
          fill={COLOR.textFaint}
        >
          Agent 去连
        </text>
        <Box x={424} y={64} w={190} label="MCP 服务" />
        <Box x={632} y={64} w={180} label="你的后端" c={COLOR.accentRed} fill={hexA(COLOR.accentRed, 0.08)} />
      </g>

      {/* MCP 那句说明：要自己写服务 + 整套权限 */}
      <g opacity={p2}>
        <text
          x={430}
          y={172}
          textAnchor="middle"
          fontFamily={FONT.family}
          fontSize={19}
          fill={COLOR.accentRed}
        >
          要自己写一套 MCP 服务，还要再搭一套权限和鉴权 —— 麻烦
        </text>
      </g>

      {/* 下：Lumina 反向 */}
      <g opacity={p3}>
        <text x={48} y={228} fontFamily={FONT.mono} fontSize={19} fill={COLOR.accent}>
          LUMINA
        </text>
        <Box
          x={48}
          y={242}
          w={150}
          label="Lumina"
          c={COLOR.accent}
          fill={hexA(COLOR.accent, 0.1)}
        />
        <Arrow x1={424} y={274} x2={216} c={COLOR.accent} />
        <text
          x={320}
          y={262}
          textAnchor="middle"
          fontFamily={FONT.family}
          fontSize={18}
          fill={COLOR.accent}
        >
          每个标签页主动注册
        </text>
        <Box x={424} y={242} w={190} label="你的前端页面" />
        <Box
          x={632}
          y={242}
          w={180}
          label="表单 / 按钮"
          c={COLOR.accentGreen}
          fill={hexA(COLOR.accentGreen, 0.1)}
        />
      </g>

      {/* 结论 */}
      <g opacity={p4}>
        <text
          x={430}
          y={360}
          textAnchor="middle"
          fontFamily={FONT.family}
          fontSize={22}
          fill={COLOR.text}
        >
          只改前端：把用户能点的表单包成工具
        </text>
        <text
          x={430}
          y={398}
          textAnchor="middle"
          fontFamily={FONT.family}
          fontSize={20}
          fill={COLOR.textFaint}
        >
          不用写后端，不用写 MCP 服务，能力范围就在这个登录用户这人当时能点的范围里
        </text>
      </g>
    </svg>
  );
};

export const PreviewRegistry: React.FC = () => {
  const frame = useCurrentFrame();
  const p = ease(frame / 14);
  return (
    <PreviewShell
      title="反向工具注册"
      sub="MCP 是 Agent 去连服务 —— 你得自己写服务、搭权限。我们是反过来：每个前端标签页主动连过来，把页面上的表单和按钮注册成工具，后端一行都不用改。"
      p={p}
    >
      <RegDiagram d={frame} />
    </PreviewShell>
  );
};
