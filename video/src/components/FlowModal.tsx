import React from 'react';
import {FlowGraph} from './FlowGraph';
import {GRAPH_H, GRAPH_W} from './flowGraph';
import {ctxVars} from './contextVars';
import './FlowModal.css';

// 流程弹窗 —— 照抄 FlowDialog.vue（标题「SOP 流程」+ 一块画布）。
//
// 真实里弹窗是 90% 宽、可拖可缩的编辑器；视频里不需要编辑，只要「点开能看完这条流」。
// 图从左到右排成一行，比弹窗宽 —— 所以这里是横向滑动，不缩小：
// 缩小会让节点上的字发虚，滑动反而像真的在看一张图。
//
// 关着的时候整个不渲染；开合由场景按帧喂 open，滑动同样由场景喂 scroll。

const PANEL_W = 1500;
/** 高度 = 图高 760 + 标题 66 + 上下留白 48 */
const PANEL_H = 880;
const HEAD_H = 66;
const PAD = 24;

/** 滑动窗口的宽：图比它宽多少，就能滑多少 */
export const VIEW_W = PANEL_W - PAD * 2;
/** 一张图总共能滑多远（px） */
export const PAN_MAX = Math.max(0, GRAPH_W - VIEW_W);

export type FlowModalProps = {
  /** 0 = 关，1 = 全开。由场景按帧喂 */
  open: number;
  /** 横向滑到哪（px）。0 = 最左，PAN_MAX = 最右 */
  scroll?: number;
};

export const FlowModal: React.FC<FlowModalProps> = ({open, scroll = 0}) => (
  // 自己带 ctxVars：这个组件可能被挂在没有 ContextCompare 的地方，
  // 变量没人注入时 var(--ctx-mask) / var(--ctx-panel) 会失效 → 遮罩和面板全透明
  <div className="fm-mask" style={{...ctxVars, opacity: open}}>
    <div
      className="fm-panel"
      style={{
        width: PANEL_W,
        height: PANEL_H,
        // 只做整像素位移，不做 scale
        transform: `translateY(${Math.round((1 - open) * 12)}px)`,
      }}
    >
      <div className="fm-head" style={{height: HEAD_H}}>
        <span className="fm-title">SOP 流程</span>
        <span className="fm-close">✕</span>
      </div>
      <div className="fm-body" style={{padding: PAD}}>
        {/* 可视窗口：overflow hidden，里面的图整块左移 = 滑动 */}
        <div className="fm-viewport" style={{width: VIEW_W, height: GRAPH_H}}>
          <div
            style={{
              width: GRAPH_W,
              height: GRAPH_H,
              transform: `translateX(${-Math.round(scroll)}px)`,
            }}
          >
            <FlowGraph />
          </div>
        </div>
      </div>
    </div>
  </div>
);
