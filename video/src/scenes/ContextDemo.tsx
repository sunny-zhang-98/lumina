import React from 'react';
import {AbsoluteFill, interpolate, useCurrentFrame} from 'remotion';
import {COLOR, EASE, FONT} from '../theme';
import type {ContextTurn} from '../components/ContextCompare';
import {ContextCompare} from '../components/ContextCompare';
import {type TimedAction} from '../components/contextActions';
import {
  CANVAS_ID,
  ClickCursor,
  useClickCursor,
  type ClickStep,
} from '../components/ClickCursor';

// 演示场景：把 ContextCompare 支持的所有操作跑一遍。
//
// 画面 = f(msgs, flow, time)：
//   msgs  完整消息内容
//   flow  动作流，每条带生效帧
//   time  当前帧 → 取 flow 的前缀 → replay 出状态
// 鼠标动画的 target 和 action 写在同一条里，不会出现「点了但状态没变」。

// ---------------------------------------------------------------- 完整消息

const MSGS: ContextTurn[] = [
  {
    no: 1,
    user: '把首页标题改成「开始对话」',
    replies: [
      {kind: 'tool', lines: ['read_file  frontend/src/pages/Home.vue']},
      {kind: 'tool_result', lines: ['读取成功，1.2KB']},
      {kind: 'text', lines: ['标题改好了，顺手把字号统一成 h1。']},
    ],
  },
  {
    no: 2,
    user: '看看组件目录里都有什么',
    replies: [
      {kind: 'tool', lines: ['list_dir  frontend/src/components']},
      {kind: 'tool_result', lines: ['12 个文件']},
      {kind: 'text', lines: ['导航、消息、输入框都在，另有三个弹层。']},
    ],
  },
  {
    no: 3,
    user: 'NavPanel 的边框调淡一点',
    replies: [
      {kind: 'text', lines: ['好，先看当前值。']},
      {kind: 'tool', lines: ['edit_file  NavPanel.css']},
      {kind: 'tool_result', lines: ['已替换 1 处']},
      {kind: 'text', lines: ['边框换成 --border-soft，对比降下来了。']},
    ],
  },
  {
    no: 4,
    user: '跑一下类型检查，再清掉旧产物',
    replies: [
      {kind: 'tool', lines: ['run_command  npx tsc --noEmit'], approval: 'pending'},
      {kind: 'tool_result', lines: ['0 error']},
      {kind: 'tool', lines: ['run_command  rm -rf dist'], approval: 'pending', danger: true},
      {kind: 'tool_result', lines: ['dist 已清空']},
      {kind: 'text', lines: ['类型干净，产物也清了。']},
    ],
  },
  {
    no: 5,
    user: '给 README 补一段用法',
    replies: [{kind: 'text', lines: ['补了「三分钟上手」一节，和正文风格对齐。']}],
  },
];

// ---------------------------------------------------------------- 动作流

const FLOW: TimedAction[] = [
  // 5 轮对话长出来
  {at: 0, action: {type: 'send', no: 1}},
  {at: 50, action: {type: 'reply', no: 1}},
  {at: 62, action: {type: 'reply', no: 1}},
  {at: 74, action: {type: 'reply', no: 1}},
  {at: 130, action: {type: 'send', no: 2}},
  {at: 180, action: {type: 'reply', no: 2}},
  {at: 192, action: {type: 'reply', no: 2}},
  {at: 204, action: {type: 'reply', no: 2}},
  {at: 260, action: {type: 'send', no: 3}},
  {at: 310, action: {type: 'reply', no: 3}},
  {at: 322, action: {type: 'reply', no: 3}},
  {at: 334, action: {type: 'reply', no: 3}},
  {at: 346, action: {type: 'reply', no: 3}},
  {at: 390, action: {type: 'send', no: 4}},
  {at: 440, action: {type: 'reply', no: 4}},
  {at: 452, action: {type: 'reply', no: 4}},
  {at: 464, action: {type: 'reply', no: 4}},
  {at: 476, action: {type: 'reply', no: 4}},
  {at: 488, action: {type: 'reply', no: 4}},
  {at: 540, action: {type: 'send', no: 5}},
  {at: 590, action: {type: 'reply', no: 5}},

  // 标记轮：排除 → 再点清除
  {at: 660, target: 'u3-exclude', action: {type: 'markTurn', turn: 3, mark: 'exclude'}},
  {at: 750, target: 'u3-exclude', action: {type: 'markTurn', turn: 3, mark: 'exclude'}},

  // 标记消息：简写 → 改判保留
  {at: 840, target: 'a4-4-summarize', action: {type: 'markMsg', key: 'a4-4', mark: 'summarize'}},
  {at: 930, target: 'a4-4-keep', action: {type: 'markMsg', key: 'a4-4', mark: 'keep'}},

  // 审核：先滚到第 4 轮看清工具卡，确认一条、拒绝一条，再点箭头回底
  {at: 1000, action: {type: 'scroll', to: 'a4-0'}},
  {at: 1090, target: 'a4-0-approve', action: {type: 'review', key: 'a4-0', verdict: 'approve'}},
  {at: 1180, target: 'a4-2-reject', action: {type: 'review', key: 'a4-2', verdict: 'reject'}},
  {at: 1270, target: 'scroll-bottom', action: {type: 'stick'}},

  // 导航：选中一轮 → 拖动多选 → 批量排除
  {at: 1360, target: 'nav-u5', action: {type: 'select', key: 'u5'}},
  {
    at: 1450,
    target: 'nav-u5',
    dragTo: 'nav-u4',
    action: {type: 'dragSelect', keys: ['u4', 'u5']},
  },
  {at: 1540, target: 'bulk-exclude', action: {type: 'bulk', mark: 'exclude'}},

  // 窗口：排除至此 → 简写至此
  {at: 1630, target: 'win-from', action: {type: 'windowFrom', turn: 3}},
  {at: 1710, target: 'win-brief', action: {type: 'windowSummarize', turn: 4}},

  // 渲染视图：开 → 关
  {at: 1790, target: 'toggle-only', action: {type: 'render', on: true}},
  {at: 1870, target: 'toggle-only', action: {type: 'render', on: false}},
];

export const CONTEXT_DEMO_FRAMES = 2050;

/** 鼠标脚本：凡带 target 的动作都对应一次点击 / 拖动 */
const STEPS: ClickStep[] = FLOW.flatMap((e, i) => {
  if (!e.target) return [];
  const next = FLOW[i + 1]?.at ?? e.at + 90;
  return [{from: e.at, duration: Math.max(60, next - e.at), target: e.target, dragTo: e.dragTo}];
});

/** 字幕：与 STEPS 一一对应 */
const CAPTIONS = [
  '点「排除」——整轮压暗，导航状态同步',
  '再点一次——标记清除，回到窗口默认',
  '点「简写」——气泡塌成虚线一行',
  '改判「保留」——助手自己说了算',
  '点「确认执行」——徽章变已确认，工具照常跑',
  '点「拒绝」——危险调用被拦下，没有结果',
  '点箭头——回到最新，重新吸底',
  '点导航行——选中这一轮，底部出批量条',
  '拖动——相邻多轮一起选中',
  '批量「排除」——一次处置多轮',
  '「排除至此」——窗口前移，前面的全排除',
  '「简写至此」——窗口再后移',
  '打开「渲染视图」——只留会进上下文的',
  '关掉——回到完整记录',
];

const clamp = {extrapolateLeft: 'clamp', extrapolateRight: 'clamp'} as const;

// ---------------------------------------------------------------- 场景

export const ContextDemo: React.FC = () => {
  const frame = useCurrentFrame();

  const cursor = useClickCursor(STEPS, {x: 1250, y: 830});

  const caption =
    cursor.stepIndex < 0
      ? '左：你看到的完整记录　右：真的发出去的 messages'
      : frame >= 1000 && frame < 1090
        ? '滚到第 4 轮——取消吸底，右下浮出回底箭头'
        : frame >= 1990
          ? '每条消息都能单独处置，窗口默认只是兜底'
          : CAPTIONS[Math.min(CAPTIONS.length - 1, cursor.stepIndex)];

  const titleIn = interpolate(frame, [0, 22], [0, 1], {...clamp, easing: EASE.out});

  return (
    <AbsoluteFill
      style={{
        backgroundColor: COLOR.bg,
        fontFamily: FONT.family,
        color: COLOR.text,
      }}
    >
      <div
        id={CANVAS_ID}
        style={{
          position: 'relative',
          width: '100%',
          height: '100%',
          padding: 40,
          boxSizing: 'border-box',
          display: 'flex',
          flexDirection: 'column',
          gap: 14,
        }}
      >
        <div
          style={{
            display: 'flex',
            alignItems: 'baseline',
            gap: 22,
            opacity: titleIn,
            transform: `translateY(${Math.round((1 - titleIn) * 8)}px)`,
          }}
        >
          <div style={{fontSize: 34, fontWeight: 700, letterSpacing: 1}}>上下文手控</div>
          <div style={{fontSize: 20, color: COLOR.textFaint, fontFamily: FONT.mono}}>
            ContextCompare · 动作驱动
          </div>
          <div style={{flex: 1}} />
          <div style={{fontSize: 26, color: COLOR.accent}}>{caption}</div>
        </div>

        {/* 组件本体：真实 UI 是网页字号，整体放大一档才看得清 */}
        <div
          style={{
            width: 1440,
            height: 700,
            flexShrink: 0,
            transform: 'scale(1.28)',
            transformOrigin: 'top left',
            display: 'flex',
          }}
        >
          <ContextCompare
            msgs={MSGS}
            flow={FLOW}
            time={frame}
            cursor={cursor}
            alwaysShowActions
          />
        </div>

        <ClickCursor state={cursor} />
      </div>
    </AbsoluteFill>
  );
};
