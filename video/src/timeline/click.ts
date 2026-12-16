// 光标那两张段表：数字只写这一次。
//
// 只给光标组件自己用 —— 外面不查段名，只查「这一步从哪帧开始」。
// 全片一个节奏（不分步骤覆盖），要调只改这里的数字。

import {accumulate, overrideSegs} from './seg';

/** 点击：.move → .hover → .press */
export const CLICK_SEG = [
  {name: 'move', frames: 42},
  {name: 'hover', frames: 30},
  {name: 'press', frames: 10},
];

/**
 * 拖动：移到起点 → 按下（这一按就是开始拖）→ 拖（hold）→ 抬手（release）。
 * 没有 hover —— 手是「一按住就走」，不是停在按钮上想一会儿
 */
export const DRAG_SEG = [
  {name: 'move', frames: 42},
  {name: 'press', frames: 10},
  {name: 'hold', frames: 60},
  // 抬手：刚一松开就交给下一步（长了下巴里会看成「停住了」）
  {name: 'release', frames: 6},
];

/** 点击段表。总长 = 这一步的时长 */
export const clickSpans = () => accumulate(CLICK_SEG);

/** 拖动段表。dragHold = 按住拖多久，覆盖表里的 hold */
export const dragSpans = () => accumulate(DRAG_SEG);