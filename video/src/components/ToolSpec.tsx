// 一个工具定义长什么样。
//
// 三块左中右：
//   左 = 一次真实的工具调用请求（参数值）
//   中 = 工具定义本身（tools.ts）
//   右 = 五张卡片（tpl 的五个子字段各渲染出来的样子），走一行出一张，累积不撤
//
// 一组连线，各管各的，互不相干：
//   左线（一根）：整张请求卡 → 定义里的 parameters 那一行
//   右线（五根）：tpl 里的 args / args_label / preview / result / result_label 五行 → 右边五张卡
//
// 一行的顺序：定义行闪 → 中块让位 → 右圆点走 → 卡片出。
// 第 1 行之前还有一段：左摇看请求卡，一根线从请求卡连到 parameters。
//
// 颜色全部取自 theme.ts。

import React from 'react';
import {interpolate} from 'remotion';
import {COLOR, EASE, FONT} from '../theme';
import {accumulate} from '../timeline/seg';
import {tokenize} from './codeColor';

const clamp = {extrapolateLeft: 'clamp', extrapolateRight: 'clamp'} as const;
const clamp01 = (v: number) => Math.max(0, Math.min(1, v));
const ease = (v: number) =>
  interpolate(clamp01(v), [0, 1], [0, 1], {...clamp, easing: EASE.out});
/** 0→1→0，用来「闪一下」 */
const pulse = (v: number) => Math.sin(Math.PI * clamp01(v));

const rgba = (hex: string, a: number) => {
  const n = parseInt(hex.slice(1), 16);
  return `rgba(${(n >> 16) & 255}, ${(n >> 8) & 255}, ${n & 255}, ${a})`;
};

// ── 代码窗的行 ────────────────────────────────────────────────────────────
//
// 直接存真实的 TS 源码行（数组下标 + 1 就是行号），着色交给 codeColor.tokenize。
// `tpl` 那五行用 findIndex 定位，不再手写行号 —— 前面加行也不会错位。
//
// tpl 的五行太长，一行放不下，拆成「键名行 + 模板值行」两段：
//   键名行（窄，只写 args:）在数据里；值（模板串）另起一行、缩进更深。

const CODE: string[] = [
  'const plugin = definePlugin({',
  "  id: 'oa',",
  "  label: '请假申请',",
  '  tools: {',
  '    leave_create: {',
  "      chineseName: '提交请假申请',",
  "      description: '在 OA 里提交一条请假申请',",
  "      parameters: { type: 'object', properties: { … } },",
  '        // type 年假/事假/病假 · start 日期 · days 天数 · reason 理由',
  '        // approvers 审批人[] · files 附件[]',
  '      async run({type, days}) { … },',
  '      // 自定义展示只有一个入口 tpl（jinja2 子集）',
  '      tpl: {',
  "        args: '<div>{% for a in approvers %}{{ a.name }}<br>{% endfor %}</div>',",
  "        args_label: '{{ type }} {{ days }} 天 · 审批 {{ approvers.length }} 人',",
  "        preview: '<b>将提交 {{ type }} {{ days }} 天</b>',",
  "        result: '<i>已创建 {{ id }}</i>',",
  "        result_label: '已创建 {{ id }}',",
  '      },',
  '    },',
  '  },',
  '})',
  "plugin.connect({ url: 'ws://localhost:3000/api/plugin-ws', token })",
];

/** 一行源码里要定位的行（0-based，就是 CODE 的下标） */
const lineOf = (needle: string): number => CODE.findIndex((l) => l.includes(needle));

/** 右块五个 tpl 子字段的行 —— 一一对应五张卡片 */
const TPL_LINES: number[] = ['args:', 'args_label:', 'preview:', 'result:', 'result_label:'].map(
  lineOf,
);

/** 左线和第 1 段动画对应的「参数声明」那一行 */
const PARAM_LINE = lineOf('parameters:');

// 中块几何（画图、算坐标、算连线都用同一组数）
const WIN_H = 44; // 标题栏
const PAD_Y = 12; // 代码区上边距
const LINE_H = 29;

// 20px 时那条长的 args 模板行会顶到窗口右边（880 - 56 行号 - 20 内边距 ≈ 800px）。
// 缩到 16px，最长的行约 700px，留白够。
const DEFINE_FONT = 16;

/** 按行号（0-based）取中间那块里那一行的垂直中点（相对中块顶部） */
const midLineY = (idx: number): number => WIN_H + PAD_Y + idx * LINE_H + LINE_H / 2;

// 左块几何：一整块 JSON 代码，没有一行行的表单
const REQ = {title: 44, padY: 18, line: 30};
const REQ_LINES = 8;
const REQ_H = REQ.title + REQ.padY * 2 + REQ_LINES * REQ.line;

/** 左块垂直中点（左线从这里出发） */
const leftAnchorY = (): number => BOX.left.y + REQ_H / 2;

// ── 版面 ──────────────────────────────────────────────────────────────────
//
// 世界宽度 = 1920（zoom 1 时正好一屏）。三块横排：
//
//   左块  x=40  w=380   → 右边缘 420
//   空当  130
//   中块  x=550 w=880   → 右边缘 1430
//   空当   50（中块让位后 = 110）
//   右块  x=1480 w=400  → 右边缘 1880
//   右边余 40
//
// zoom 的硬约束：中块 + 让位 + 右块 同时进画面 = 880 + 60 + 400 = 1340，
// 1920 / 1340 ≈ 1.43，再留边距取 1.2。

const BOX = {
  left: {x: 40, y: 250, w: 380},
  mid: {x: 550, y: 160, w: 880, h: 780},
  right: {x: 1480, y: 190, w: 400},
} as const;

/** 中块让位的位移 —— 全片只有这一个数 */
const GIVE_WAY = 60;

const MID_CX = BOX.mid.x + BOX.mid.w / 2;
const MID_CY = BOX.mid.y + BOX.mid.h / 2;

// ── 段 ────────────────────────────────────────────────────────────────────

const SEGS = [
  {name: 'enter', frames: 20},
  {name: 'panLeft', frames: 24},
  {name: 'lookLeft', frames: 24},
  {name: 'row1', frames: 44},
  {name: 'row2', frames: 44},
  {name: 'row3', frames: 44},
  {name: 'row4', frames: 44},
  {name: 'row5', frames: 44},
  {name: 'all', frames: 70},
  {name: 'hold', frames: 30},
];
const S = accumulate(SEGS);
export const TOOLSPEC_FRAMES = S.total;

/** 一段「走一行」内部的分段 */
const ROW_SEGS = [
  {name: 'pick', frames: 10}, // 左：请求卡那一行亮
  {name: 'flow', frames: 10}, // 左线：圆点从请求行走到定义行
  {name: 'hit', frames: 12}, // 定义那一行闪一下
  {name: 'make', frames: 16}, // 中块让位
  {name: 'out', frames: 10}, // 右线：圆点从定义行走到右块卡片
  {name: 'show', frames: 12}, // 卡片长出来
];
const RS = accumulate(ROW_SEGS);

const rowT = (t: number, i: number) => t - S.at(`row${i + 1}`).from;

// ── 左块：一次真实的工具调用（纯 JSON） ───────────────────────────────────

// 一次调用的参数，就是一段纯 JSON。键名走强调色，数字走暖色。
// 参数故意做得复杂：4 个字段里有两个是结构化的
//   - 审批人：数组，三个对象（会渲染成三行）
//   - 附件：数组，两条（会渲染成两行）
// 这样 args（多块视图）和 args_label（一行摘要）就看得出一眼差别。
type Tok = {t: string; c?: string; dim?: boolean};

const JSON_LINES: Tok[][] = [
  [{t: '{'}],
  [{t: '  "type"', c: COLOR.accent}, {t: ': '}, {t: '"年假"'}],
  [{t: '  "start"', c: COLOR.accent}, {t: ': '}, {t: '"2024-06-03"'}],
  [{t: '  "days"', c: COLOR.accent}, {t: ': '}, {t: '3', c: COLOR.accentWarm}],
  [{t: '  "reason"', c: COLOR.accent}, {t: ': '}, {t: '"回老家办事"'}],
  [{t: '  "approvers"', c: COLOR.accent}, {t: ': ['}, {t: '…', dim: true}],
  [{t: '  "files"', c: COLOR.accent}, {t: ': ['}, {t: '…', dim: true}],
  [{t: '}'}],
];

const RequestCard: React.FC<{hot: boolean}> = ({hot}) => (
  <div
    style={{
      width: BOX.left.w,
      borderRadius: 14,
      border: `1px solid ${hot ? COLOR.accent : COLOR.border}`,
      background: COLOR.panel,
      overflow: 'hidden',
    }}
  >
    <div
      style={{
        height: REQ.title,
        display: 'flex',
        alignItems: 'center',
        gap: 12,
        padding: '0 18px',
        borderBottom: `1px solid ${COLOR.border}`,
        background: COLOR.surface2,
      }}
    >
      <span style={{fontFamily: FONT.mono, fontSize: 17, color: COLOR.textDim}}>
        oa.leave.create
      </span>
      <span style={{fontFamily: FONT.mono, fontSize: 15, color: COLOR.textFaint}}>
        args
      </span>
    </div>

    <div style={{padding: `${REQ.padY}px 18px`}}>
      {JSON_LINES.map((toks, i) => (
        <div
          key={i}
          style={{
            fontFamily: FONT.mono,
            fontSize: 18,
            lineHeight: `${REQ.line}px`,
            height: REQ.line,
            whiteSpace: 'pre',
            color: COLOR.text,
          }}
        >
          {toks.map((tk, j) => (
            <span
              key={j}
              style={{
                color: tk.c ?? (tk.dim ? COLOR.textFaint : COLOR.text),
                opacity: tk.dim ? 0.7 : 1,
              }}
            >
              {tk.t}
            </span>
          ))}
        </div>
      ))}
    </div>
  </div>
);

// ── 右块：五张渲染卡片 ────────────────────────────────────────────────────
//
// 卡片是正常大小（参数名 + 中文名 + 渲染出来的那一眼），五张竖着排。
// 连线的终点是「卡片左边缘的中点」——所以卡片位置怎么排，线就跟着连到哪。
// 五张卡片等高等距，总高 = 5×H + 4×GAP，右块整体对到中间那五行的垂直中点。

const RIGHT_CARD_W = 400;
const RIGHT_CARD_H = 110;
const RIGHT_GAP = 12;

/** 五张卡片总高 */
const RIGHT_TOTAL_H = TPL_LINES.length * RIGHT_CARD_H + (TPL_LINES.length - 1) * RIGHT_GAP;

const card: React.CSSProperties = {
  border: `1px solid ${COLOR.border}`,
  borderRadius: 12,
  background: COLOR.panel,
  padding: '14px 18px',
  height: RIGHT_CARD_H,
  boxSizing: 'border-box',
};

/** 卡片标题行：英文参数名 + 中文名 */
const Kicker: React.FC<{en: string; zh: string}> = ({en, zh}) => (
  <div style={{display: 'flex', alignItems: 'baseline', gap: 8, marginBottom: 8}}>
    <span
      style={{
        fontFamily: FONT.mono,
        fontSize: 14,
        letterSpacing: 1,
        color: COLOR.accent,
      }}
    >
      {en}
    </span>
    <span style={{fontSize: 15, color: COLOR.textDim}}>{zh}</span>
  </div>
);

// 渲染出来的那一眼：不套框，靠一条竖色条 + 字重字号拉开层次。
// 强调的部分（数字、日期、结果 id）用强调色 + 粗体，说明字用淡色小字。
const Bar: React.FC<{color: string; children: React.ReactNode}> = ({
  color,
  children,
}) => (
  <div
    style={{
      borderLeft: `3px solid ${color}`,
      paddingLeft: 12,
      display: 'flex',
      alignItems: 'baseline',
      flexWrap: 'wrap',
      gap: 6,
    }}
  >
    {children}
  </div>
);

/** 正文里的一个词 */
const W: React.FC<{children: React.ReactNode; dim?: boolean}> = ({children, dim}) => (
  <span style={{fontSize: dim ? 15 : 20, color: dim ? COLOR.textDim : COLOR.text}}>
    {children}
  </span>
);

/** 强调的数字/日期/id */
const Em: React.FC<{children: React.ReactNode; color?: string}> = ({
  children,
  color,
}) => (
  <span
    style={{
      fontFamily: FONT.mono,
      fontSize: 22,
      fontWeight: 700,
      color: color ?? COLOR.accent,
    }}
  >
    {children}
  </span>
);

const demo = (i: number): React.ReactNode => {
  if (i === 0)
    return (
      <div style={card}>
        <Kicker en="tpl.args" zh="参数视图 · 沙箱 iframe 里渲染" />
        <div style={{fontFamily: FONT.mono, fontSize: 15, color: COLOR.text, lineHeight: '20px'}}>
          <div>
            <span style={{color: COLOR.textDim}}>类型</span> <Em>年假</Em>
            <span style={{color: COLOR.textFaint}}> · </span>
            <span style={{color: COLOR.textDim}}>起</span> <Em>6/3</Em>
            <span style={{color: COLOR.textFaint}}> · </span>
            <Em>3</Em>
            <span style={{color: COLOR.textDim}}> 天</span>
          </div>
          <div style={{color: COLOR.textDim}}>
            审批人 <span style={{color: COLOR.text}}>张三 · 李四 · 王五</span>（3 人）
          </div>
          <div style={{color: COLOR.textDim}}>
            附件 <span style={{color: COLOR.text}}>病假条.jpg · 诊断证明.pdf</span>
          </div>
        </div>
      </div>
    );
  if (i === 1)
    return (
      <div style={card}>
        <Kicker en="tpl.args_label" zh="参数单行摘要 · 一条" />
        <div style={{fontFamily: FONT.mono, fontSize: 17, color: COLOR.text, whiteSpace: 'nowrap'}}>
          年假 <Em>3</Em> 天 6/3 起 · 审批 3 人 · 2 个附件
        </div>
      </div>
    );
  if (i === 2)
    return (
      <div style={card}>
        <Kicker en="tpl.preview" zh="执行前预览" />
        <Bar color={COLOR.accent}>
          <W dim>将提交</W>
          <W>年假</W>
          <Em>3</Em>
          <W dim>天</W>
          <W dim>·</W>
          <Em>6/3</Em>
          <W dim>起</W>
        </Bar>
      </div>
    );
  if (i === 3)
    return (
      <div style={card}>
        <Kicker en="tpl.result" zh="结果渲染" />
        <Bar color={COLOR.accentGreen}>
          <span style={{fontSize: 20, fontWeight: 700, color: COLOR.text}}>已创建</span>
          <Em color={COLOR.accentGreen}>OA-20240603-1024</Em>
        </Bar>
      </div>
    );
  return (
    <div style={card}>
      <Kicker en="tpl.result_label" zh="结果单行摘要" />
      <div style={{fontFamily: FONT.mono, fontSize: 19, color: COLOR.text}}>
        已创建 <Em color={COLOR.accentGreen}>OA-20240603-1024</Em>
      </div>
    </div>
  );
};

// ── 中块让位进度 0..1 ─────────────────────────────────────────────────────

const giveWayAt = (t: number): number => {
  const d = rowT(t, 0) - RS.at('make').from;
  return ease(d / RS.at('make').frames);
};

// ── 镜头 ──────────────────────────────────────────────────────────────────
//
// 屏幕点 = (世界点 - 镜头中心) * zoom + (960, 540)。
// 所以想让世界点 C 落在画面正中，镜头中心就取 C。
//
type Cam = {cx: number; cy: number; zoom: number; mode: 'solo' | 'left' | 'pair' | 'all'};

// 三档的 zoom，不是拍的，是从「要看见什么」倒推的：
//
// solo：只看得见中块（880 宽）→ 宽够了；高度 680 + 标题区 130 + 下边 60 = 870，
//       1080/870 ≈ 1.24，取 1.2。
//
// pair：中块让位后 490 .. 右块 1880 → 宽 1390，两边各留 60 → 1510，
//       1920/1510 ≈ 1.27，取 1.2（和 solo 同档，切镜头时不会忽大忽小）。
//
// left：只看得见左块（380 宽）+ 中块左半露一点，取 1.2 就好。

const Z_SOLO = 1.2;
const Z_PAIR = 1.2;
const Z_LEFT = 1.2;
const Z_ALL = 1;

/** 只给中块：中块中心落画面正中 */
const camSolo = (): Cam => ({cx: MID_CX, cy: MID_CY, zoom: Z_SOLO, mode: 'solo'});

/** 中块 + 右块：两块的横向中点落画面正中 */
const camPair = (): Cam => {
  const leftEdge = BOX.mid.x - GIVE_WAY;
  const rightEdge = BOX.right.x + BOX.right.w;
  return {cx: (leftEdge + rightEdge) / 2, cy: MID_CY, zoom: Z_PAIR, mode: 'pair'};
};

/** 左块：左块中心落在屏幕 x≈300 */
const camLeft = (): Cam => ({
  cx: BOX.left.x + BOX.left.w / 2 + (960 - 300) / Z_LEFT,
  cy: MID_CY,
  zoom: Z_LEFT,
  mode: 'left',
});

/** 三块：世界横向中点 960 */
const camAll = (): Cam => ({cx: 960, cy: MID_CY, zoom: Z_ALL, mode: 'all'});

const lerpCam = (a: Cam, b: Cam, p: number): Cam => ({
  cx: a.cx + (b.cx - a.cx) * p,
  cy: a.cy + (b.cy - a.cy) * p,
  zoom: a.zoom + (b.zoom - a.zoom) * p,
  mode: p < 0.5 ? a.mode : b.mode,
});

const camAt = (t: number): Cam => {
  const panLeft = S.at('panLeft');
  const r1 = S.at('row1');
  // 左圆点到达中块那一刻，镜头从「看左块」直接摇到「中块 + 右块」
  const back = r1.from + RS.at('hit').from;
  const all = S.at('all');

  if (t < panLeft.from) return camSolo();
  if (t < panLeft.to) {
    return lerpCam(camSolo(), camLeft(), ease((t - panLeft.from) / panLeft.frames));
  }
  if (t < back) return camLeft();
  if (t < back + 30) return lerpCam(camLeft(), camPair(), ease((t - back) / 30));
  if (t < all.from) return camPair();
  if (t < all.from + all.frames) {
    return lerpCam(camPair(), camAll(), ease((t - all.from) / all.frames));
  }
  return camAll();
};

// ── 连线：tpl 的第 i 个子字段行 → 右块第 i 张卡片 ─────────────────────────

type Pt = {x: number; y: number};
type Bez = {p0: Pt; p1: Pt; p2: Pt; p3: Pt};

/** 三次贝塞尔上的点（起点/终点切线水平） */
const bezPoint = (b: Bez, t: number): Pt => {
  const u = 1 - t;
  const a = u * u * u;
  const bb = 3 * u * u * t;
  const c = 3 * u * t * t;
  const d = t * t * t;
  return {
    x: a * b.p0.x + bb * b.p1.x + c * b.p2.x + d * b.p3.x,
    y: a * b.p0.y + bb * b.p1.y + c * b.p2.y + d * b.p3.y,
  };
};

/**
 * 右块第一张卡片的 top（世界坐标）。
 * 让五张卡片的垂直中点 = tpl 那五行（args / args_label / preview / result / result_label）的垂直中点。
 */
const rightTop = (): number => {
  const firstRowY = BOX.mid.y + midLineY(TPL_LINES[0]);
  const lastRowY = BOX.mid.y + midLineY(TPL_LINES[TPL_LINES.length - 1]);
  const rowsCenter = (firstRowY + lastRowY) / 2;
  return rowsCenter - RIGHT_TOTAL_H / 2;
};

/** 第 i 张卡片左边缘的中点（连线终点） */
const rightCardAnchor = (i: number): Pt => ({
  x: BOX.right.x,
  y: rightTop() + i * (RIGHT_CARD_H + RIGHT_GAP) + RIGHT_CARD_H / 2,
});

/**
 * 左线（只有一根）：整张请求卡 → 定义里的 parameters 那一行。
 * 左边是「一次调用」，中间是「这一条声明的参数」，两边是一对一，
 * 不是左边四个字段分别连到右边那五行。
 */
const leftLinkOf = (shift: number): Bez => {
  const x1 = BOX.left.x + BOX.left.w;
  const y1 = leftAnchorY();
  const x2 = BOX.mid.x - shift;
  const y2 = BOX.mid.y + midLineY(PARAM_LINE);
  const dx = (x2 - x1) / 2;
  return {
    p0: {x: x1, y: y1},
    p1: {x: x1 + dx, y: y1},
    p2: {x: x2 - dx, y: y2},
    p3: {x: x2, y: y2},
  };
};

/** 右线：tpl 第 i 个子字段行 → 第 i 张卡片左边缘中点 */
const rightLinkOf = (i: number, shift: number): Bez => {
  const x1 = BOX.mid.x + BOX.mid.w - shift;
  const y1 = BOX.mid.y + midLineY(TPL_LINES[i]);
  const p3 = rightCardAnchor(i);
  const dx = (p3.x - x1) / 2;
  return {
    p0: {x: x1, y: y1},
    p1: {x: x1 + dx, y: y1},
    p2: {x: p3.x - dx, y: p3.y},
    p3,
  };
};

const bezPath = (b: Bez): string =>
  `M ${b.p0.x} ${b.p0.y} C ${b.p1.x} ${b.p1.y}, ${b.p2.x} ${b.p2.y}, ${b.p3.x} ${b.p3.y}`;

/** 一条连线 + 沿它走的圆点 */
const Wire: React.FC<{b: Bez; p: number; hitP: number; fade: number}> = ({
  b,
  p,
  hitP,
  fade,
}) => {
  const dot = bezPoint(b, p);
  return (
    <g opacity={fade}>
      <path
        d={bezPath(b)}
        fill="none"
        stroke={COLOR.accent}
        strokeWidth={2.5}
        pathLength={1}
        strokeDasharray={1}
        strokeDashoffset={1 - p}
      />
      <circle cx={b.p0.x} cy={b.p0.y} r={3.5} fill={COLOR.accent} />
      {p >= 1 ? (
        <circle
          cx={b.p3.x}
          cy={b.p3.y}
          r={4 + 12 * pulse(hitP)}
          fill="none"
          stroke={COLOR.accent}
          strokeWidth={2.5}
        />
      ) : (
        <circle cx={dot.x} cy={dot.y} r={7} fill={COLOR.accent} />
      )}
    </g>
  );
};

/** 左线层：只有一根。第 1 行的 flow 段里走，到达后淡掉 */
const LeftLinks: React.FC<{t: number; shift: number}> = ({t, shift}) => {
  const d = rowT(t, 0);
  if (d < RS.at('flow').from) return null;
  const p = ease((d - RS.at('flow').from) / RS.at('flow').frames);
  if (p <= 0) return null;
  const hitP = (d - RS.at('hit').from) / RS.at('hit').frames;
  const fade = d > RS.at('hit').to ? 0.22 : 1;

  return (
    <svg
      style={{position: 'absolute', left: 0, top: 0, overflow: 'visible', pointerEvents: 'none'}}
      width={1}
      height={1}
    >
      <Wire b={leftLinkOf(shift)} p={p} hitP={hitP} fade={fade} />
    </svg>
  );
};

/** 右线层：定义行 → 卡片。走完（out 结束）之后淡掉 */
const RightLinks: React.FC<{t: number; shift: number}> = ({t, shift}) => {
  const items: React.ReactNode[] = [];
  TPL_LINES.forEach((_, i) => {
    const d = rowT(t, i);
    if (d < RS.at('out').from) return;
    const p = ease((d - RS.at('out').from) / RS.at('out').frames);
    if (p <= 0) return;
    const hitP = (d - RS.at('show').from) / RS.at('show').frames;
    const fade = d > RS.at('show').to ? 0.22 : 1;
    items.push(
      <Wire key={i} b={rightLinkOf(i, shift)} p={p} hitP={hitP} fade={fade} />,
    );
  });
  return (
    <svg
      style={{position: 'absolute', left: 0, top: 0, overflow: 'visible', pointerEvents: 'none'}}
      width={1}
      height={1}
    >
      {items}
    </svg>
  );
};

// ── 组装 ──────────────────────────────────────────────────────────────────

// 镜头的每个景别，谁看得见。
const FOCUS_OPACITY = {
  solo: {left: 0, right: 0},
  pair: {left: 0, right: 1},
  left: {left: 1, right: 0},
  all: {left: 1, right: 1},
} as const;

export const ToolSpec: React.FC<{t: number}> = ({t}) => {
  const cam = camAt(t);
  const fadeIn = interpolate(t, [0, 14], [0, 1], {...clamp, easing: EASE.out});
  const shift = giveWayAt(t) * GIVE_WAY;

  // 左块亮：左线在走的那一小段（整张卡一起亮，不逐字段）
  const d0 = rowT(t, 0);
  const leftHot = d0 >= RS.at('pick').from && d0 < RS.at('hit').to;

  const vis = FOCUS_OPACITY[cam.mode];

  return (
    <div
      style={{
        position: 'absolute',
        inset: 0,
        fontFamily: FONT.family,
        overflow: 'hidden',
      }}
    >
      {/* 这一步在讲什么。固定在画面上方，不跟镜头走 */}
      <div
        style={{
          position: 'absolute',
          left: 0,
          right: 0,
          top: 60,
          textAlign: 'center',
          fontSize: 34,
          fontWeight: 700,
          color: COLOR.text,
          opacity: fadeIn,
        }}
      >
        一个工具定义：不止名字、参数和实现
      </div>

      {/* 摄像机：世界坐标 → 屏幕 = (世界 - 镜头中心) * zoom + 画面中心 */}
      <div
        style={{
          position: 'absolute',
          inset: 0,
          transform: `translate(${960 - cam.cx * cam.zoom}px, ${540 - cam.cy * cam.zoom}px) scale(${cam.zoom})`,
          transformOrigin: '0 0',
        }}
      >
        {/* 左：请求卡 */}
        <div
          style={{
            position: 'absolute',
            left: BOX.left.x,
            top: BOX.left.y,
            opacity: vis.left,
          }}
        >
          <RequestCard hot={leftHot} />
        </div>

        {/* 中：定义 */}
        <div
          style={{
            position: 'absolute',
            left: BOX.mid.x - shift,
            top: BOX.mid.y,
            width: BOX.mid.w,
            height: BOX.mid.h,
            borderRadius: 14,
            border: `1px solid ${COLOR.border}`,
            background: COLOR.bgSoft,
            overflow: 'hidden',
          }}
        >
          <div
            style={{
              height: WIN_H,
              display: 'flex',
              alignItems: 'center',
              gap: 14,
              padding: '0 20px',
              borderBottom: `1px solid ${COLOR.border}`,
              background: COLOR.surface2,
            }}
          >
            <span style={{fontFamily: FONT.mono, fontSize: 18, color: COLOR.textDim}}>
              tools.ts
            </span>
            <span style={{fontFamily: FONT.mono, fontSize: 15, color: COLOR.textFaint}}>
              definePlugin
            </span>
          </div>

          <div style={{padding: `${PAD_Y}px 0`}}>
            {CODE.map((line, idx) => {
              // tpl 里那五行各跟自己那张卡片走；parameters 那行跟着第 1 段走
              const tplIdx = TPL_LINES.indexOf(idx);
              const rowIdx = tplIdx >= 0 ? tplIdx : idx === PARAM_LINE ? 0 : undefined;
              const d = rowIdx === undefined ? -1 : rowT(t, rowIdx);
              const hitAt = rowIdx === undefined ? Infinity : RS.at('hit').from;
              const lit = d >= hitAt;
              const flash = lit ? pulse((d - hitAt) / RS.at('hit').frames) : 0;
              return (
                <div
                  key={idx}
                  style={{
                    display: 'flex',
                    alignItems: 'center',
                    height: LINE_H,
                    background: lit
                      ? rgba(COLOR.accent, 0.1 + 0.22 * flash)
                      : 'transparent',
                  }}
                >
                  <span
                    style={{
                      width: 56,
                      paddingRight: 16,
                      textAlign: 'right',
                      fontFamily: FONT.mono,
                      fontSize: 17,
                      color: COLOR.textFaint,
                    }}
                  >
                    {idx + 1}
                  </span>
                  <span
                    style={{
                      fontFamily: FONT.mono,
                      fontSize: DEFINE_FONT,
                      whiteSpace: 'pre',
                    }}
                  >
                    {tokenize(line, 'ts')}
                  </span>
                </div>
              );
            })}
          </div>
        </div>

        {/* 右：五张卡片，竖排（连线终点由 rightCardAnchor 算，跟着卡片走） */}
        <div
          style={{
            position: 'absolute',
            left: BOX.right.x,
            top: rightTop(),
            width: RIGHT_CARD_W,
            display: 'flex',
            flexDirection: 'column',
            gap: RIGHT_GAP,
            opacity: vis.right,
          }}
        >
          {TPL_LINES.map((_, i) => {
            const p = ease((rowT(t, i) - RS.at('show').from) / RS.at('show').frames);
            if (p <= 0) return null;
            return (
              <div
                key={i}
                style={{
                  opacity: p,
                  transform: `translateY(${Math.round((1 - p) * 12)}px)`,
                }}
              >
                {demo(i)}
              </div>
            );
          })}
        </div>

        {/* 两条独立的线：左（请求→定义）和 右（定义→卡片） */}
        {vis.left ? <LeftLinks t={t} shift={shift} /> : null}
        {vis.right ? <RightLinks t={t} shift={shift} /> : null}
      </div>
    </div>
  );
};
