// 本章各节的段表。
//
// 时间点只写在这里，组件里一律查 S.at(name)。
// 章里的 pause(N) 直接引用导出的 *_FRAMES，不再手写数字 —— 改一处，两边一起变。
//
// 段名的 `from` / `to` 都是「相对这张表开头」的帧 —— 子组件吃的是减过的
// 相对帧，所以想嵌多深都行，只要传相对帧。
//
// world / connect / tabs / mode 四节共用 World 那一套左右面板，时间点被左右
// 两边同时读，所以并成一张 WORLD 表（段名带前缀）。

import {accumulate} from '../timeline/seg';

// ── npm：讲「npm i 一个包」 ────────────────────────────────────────────

export const NPM_SEGS = [
  {name: 'enter', frames: 18}, // 整块淡入
  {name: 'type', frames: 74}, // 命令打字（16 起笔，56 帧打完 = 92）
  {name: 'done', frames: 58}, // added 1 package 那一行
];
export const NPM = accumulate(NPM_SEGS);
export const NPM_FRAMES = NPM.total;

// ── world / connect / tabs / mode：共用 World 那套左右面板的四节 ──────────
//
// 每节一张独立表（时间点都从 0 起），因为四个 pause 是各自独立的。
// 共用的是「面板进出场」那套动画代码，不是时间点。

export const WORLD_SEGS = [
  {name: 'in', frames: 20}, // 标题淡入
  {name: 'pan', frames: 20}, // 面板推近
];
export const WORLD = accumulate(WORLD_SEGS);
export const W_WORLD_FRAMES = WORLD.total;

export const CONNECT_SEGS = [
  {name: 'idle', frames: 40}, // 「连接 Lumina」按钮
  {name: 'connecting', frames: 10}, // 连接中（20 → 60）
  {name: 'line', frames: 20}, // 连线画出去（60 → 120）
  {name: 'done', frames: 40}, // 连上，工具列表出来（120 → 180）
];
export const CONNECT = accumulate(CONNECT_SEGS);
export const W_CONNECT_FRAMES = CONNECT.total;

export const TABS_SEGS = [
  {name: 'enter', frames: 30}, // 标题、面板进来
  {name: 'line', frames: 20}, // 四根连线画出去（30 → 90）
  {name: 'hold', frames: 20}, // 画完停一下（→ 120）
  {name: 'pick', frames: 30}, // 四个实例依次点亮（每 15 一个，→ 180）
  {name: 'rest', frames: 20}, // 停一下（→ 200）
];
export const TABS = accumulate(TABS_SEGS);
export const TABS_SEG = TABS;
export const W_TABS_FRAMES = TABS.total;

export const MODE_SEGS = [
  {name: 'enter', frames: 30}, // 面板出来
  {name: 'tick', frames: 50}, // 三个工具依次勾上（每 30 一个）
  {name: 'rest', frames: 30}, // 停一下（→ 150）
];
export const MODE = accumulate(MODE_SEGS);
export const W_MODE_FRAMES = MODE.total;
// ── outro：三行收尾 ────────────────────────────────────────────────────

export const OUTRO_SEGS = [
  {name: 'l1', frames: 32}, // 第一行起
  {name: 'l2', frames: 32},
  {name: 'l3', frames: 32},
  {name: 'rest', frames: 74}, // 留在屏幕上
];
export const OUTRO = accumulate(OUTRO_SEGS);
export const OUTRO_FRAMES = OUTRO.total;

// ── cases：五个快切场景 ────────────────────────────────────────────────

export const CASE_SEGS = [
  {name: 'c1', frames: 112},
  {name: 'c2', frames: 112},
  {name: 'c3', frames: 112},
  {name: 'c4', frames: 112},
  {name: 'c5', frames: 112},
];
export const CASES_SEG = accumulate(CASE_SEGS);
export const CASES_FRAMES = CASES_SEG.total;

/** 每个 case 内部：前段看左边页面，后段把镜头交给右边 Lumina */
export const CASE_INNER_SEGS = [
  {name: 'page', frames: 70},
  {name: 'hand', frames: 16},
  {name: 'rest', frames: 26},
];
export const CASE_INNER = accumulate(CASE_INNER_SEGS);
