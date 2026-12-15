import React from 'react';
import {AbsoluteFill, interpolate, useCurrentFrame} from 'remotion';
import {COLOR, EASE, FONT} from '../theme';
import {ContextCompare} from '../components/ContextCompare';
import {StorySfx} from '../components/StorySfx';
import {
  EMPTY_STATE,
  reduce,
  type Action,
} from '../components/contextActions';
import type {ContextState} from '../components/contextActions';
import {
  CANVAS_ID,
  ClickCursor,
  useClickCursor,
  type ClickStep,
} from '../components/ClickCursor';
import {makeStory, type Step} from '../story';

// 演示场景：把 ContextCompare 支持的所有操作跑一遍。
//
// 画面 = f(story, time)：
//   story  一张时刻表：动作、时长、字幕、鼠标点谁都在一条 step 里
//   time   当前帧 → story 取 state / 字幕 / 鼠标位置
// 鼠标和状态同源，不会出现「点了但状态没变」。

/** 一步：有 target 就自动等 CLICK_SETTLE 再生效 */
const beat = (
  dur: number,
  action: Action,
  extra: {target?: string; dragTo?: string} = {},
): Step<Action> => ({dur, action, ...extra});

const STORY = makeStory<ContextState, Action>(EMPTY_STATE, reduce, [
  // 默认就在渲染视图：只显示会进上下文的消息
  beat(20, {type: 'render', on: true}, {
  }),

  // ── 轮 1-5：调查 → 确认方案 → 开始开发，一条条长出来
  beat(46, {type: 'send', id: 't1', no: 1, userId: 'u1', user: '把首页标题改成「开始对话」'}),
  beat(12, {
    type: 'reply',
    turnId: 't1',
    id: 'a1-0',
    block: {kind: 'tool', lines: ['read_file  frontend/src/pages/Home.vue']},
  }),
  beat(12, {
    type: 'reply',
    turnId: 't1',
    id: 'r1-1',
    block: {kind: 'tool_result', lines: ['读取成功，1.2KB']},
  }),
  beat(40, {
    type: 'reply',
    turnId: 't1',
    id: 'a1-2',
    block: {kind: 'text', lines: ['标题改好了，顺手把字号统一成 h1。']},
  }),

  beat(46, {type: 'send', id: 't2', no: 2, userId: 'u2', user: '看看组件目录里都有什么'}),
  beat(12, {
    type: 'reply',
    turnId: 't2',
    id: 'a2-0',
    block: {kind: 'tool', lines: ['list_dir  frontend/src/components']},
  }),
  beat(12, {
    type: 'reply',
    turnId: 't2',
    id: 'r2-1',
    block: {kind: 'tool_result', lines: ['12 个文件']},
  }),
  beat(40, {
    type: 'reply',
    turnId: 't2',
    id: 'a2-2',
    block: {kind: 'text', lines: ['导航、消息、输入框都在，另有三个弹层。']},
  }),

  beat(46, {type: 'send', id: 't3', no: 3, userId: 'u3', user: 'NavPanel 的边框调淡一点'}),
  beat(12, {
    type: 'reply',
    turnId: 't3',
    id: 'a3-0',
    block: {kind: 'text', lines: ['好，先看当前值。']},
  }),
  beat(12, {
    type: 'reply',
    turnId: 't3',
    id: 'a3-1',
    block: {kind: 'tool', lines: ['edit_file  NavPanel.css']},
  }),
  beat(12, {
    type: 'reply',
    turnId: 't3',
    id: 'r3-2',
    block: {kind: 'tool_result', lines: ['已替换 1 处']},
  }),
  beat(38, {
    type: 'reply',
    turnId: 't3',
    id: 'a3-3',
    block: {kind: 'text', lines: ['边框换成 --border-soft，对比降下来了。']},
  }),

  beat(46, {type: 'send', id: 't4', no: 4, userId: 'u4', user: '跑一下类型检查，再清掉旧产物'}),
  beat(12, {
    type: 'reply',
    turnId: 't4',
    id: 'a4-0',
    block: {kind: 'tool', lines: ['run_command  npx tsc --noEmit']},
  }),
  beat(12, {
    type: 'reply',
    turnId: 't4',
    id: 'r4-1',
    block: {kind: 'tool_result', lines: ['0 error']},
  }),
  beat(12, {
    type: 'reply',
    turnId: 't4',
    id: 'a4-2',
    block: {kind: 'tool', lines: ['run_command  rm -rf dist'], danger: true},
  }),
  beat(12, {
    type: 'reply',
    turnId: 't4',
    id: 'r4-3',
    block: {kind: 'tool_result', lines: ['dist 已清空']},
  }),
  beat(46, {
    type: 'reply',
    turnId: 't4',
    id: 'a4-4',
    block: {kind: 'text', lines: ['类型干净，产物也清了。']},
  }),

  beat(46, {type: 'send', id: 't5', no: 5, userId: 'u5', user: '给 README 补一段用法'}),
  beat(74, {
    type: 'reply',
    turnId: 't5',
    id: 'a5-0',
    block: {kind: 'text', lines: ['补了「三分钟上手」一节，和正文风格对齐。']},
  }),

  // ── 光标移入助手消息：先简写一张工具卡，再删掉一条
  beat(100, {type: 'markMsg', id: 'a4-0', mark: 'summarize'}, {
    target: 'a4-0-summarize',
  }),
  beat(100, {type: 'markMsg', id: 'a4-2', mark: 'exclude'}, {
    target: 'a4-2-exclude',
  }),

  // ── 视角拉到全局，再对整轮下手
  beat(80, {type: 'scroll', to: 'u1'}),
  beat(100, {type: 'markTurn', turnId: 't2', mark: 'summarize'}, {
    target: 'u2-summarize',
  }),
  beat(100, {type: 'markTurn', turnId: 't3', mark: 'exclude'}, {
    target: 'u3-exclude',
  }),

  // ── 退出渲染视图：消失的都回来，标记还留着
  beat(70, {type: 'render', on: false}, {
    target: 'toggle-only',
  }),
  beat(90, {type: 'stick'}, {
    target: 'scroll-bottom',
  }),

  // ── 五轮开发疑问（事后证明不需要进上下文）
  beat(46, {type: 'send', id: 't6', no: 6, userId: 'u6', user: '这个项目用什么构建工具？'}, {
  }),
  beat(34, {
    type: 'reply',
    turnId: 't6',
    id: 'a6-0',
    block: {kind: 'text', lines: ['Vite + TypeScript，Rust 侧单独 cargo。']},
  }),
  beat(46, {type: 'send', id: 't7', no: 7, userId: 'u7', user: 'ContextCompare 每帧 replay 会不会卡？'}),
  beat(34, {
    type: 'reply',
    turnId: 't7',
    id: 'a7-0',
    block: {kind: 'text', lines: ['动作不到 50 条，filter + reduce 是微秒级。']},
  }),
  beat(46, {type: 'send', id: 't8', no: 8, userId: 'u8', user: 'CLICK_SETTLE 为什么是 54 帧？'}),
  beat(34, {
    type: 'reply',
    turnId: 't8',
    id: 'a8-0',
    block: {kind: 'text', lines: ['光标移动 42 帧、按下 12 帧，正好落到按钮上。']},
  }),
  beat(46, {type: 'send', id: 't9', no: 9, userId: 'u9', user: 'stick 和 scrollTo 为什么不能合成一个？'}),
  beat(34, {
    type: 'reply',
    turnId: 't9',
    id: 'a9-0',
    block: {kind: 'text', lines: ['一个是永远跟最新，一个是停在某处，语义不同。']},
  }),
  beat(46, {type: 'send', id: 't10', no: 10, userId: 'u10', user: '审核结果为什么放 state 不放数据？'}),
  beat(74, {
    type: 'reply',
    turnId: 't10',
    id: 'a10-0',
    block: {kind: 'text', lines: ['数据是历史记录，state 是这一帧的选择。']},
  }),

  // ── 导航里按住拖动，一次选中这五轮，批量排除
  beat(90, {type: 'select', key: 't6'}, {
    target: 'nav-t6',
  }),
  beat(62, {type: 'dragSelect', keys: ['t6', 't7', 't8', 't9', 't10']}, {
    target: 'nav-t6',
    dragTo: 'nav-t10',
  }),
  beat(98, {type: 'bulk', mark: 'exclude'}, {
    target: 'bulk-exclude',
  }),

  // ── 其中两轮后来发现问题，直接改判保留
  beat(70, {type: 'scroll', to: 'u6'}),
  beat(100, {type: 'markTurn', turnId: 't7', mark: 'keep'}, {target: 'u7-keep'}),
  beat(70, {type: 'scroll', to: 'u9'}),
  beat(70, {type: 'markTurn', turnId: 't9', mark: 'keep'}, {target: 'u9-keep'}),

  // ── 继续往下开发
  beat(80, {type: 'stick'}, {target: 'scroll-bottom'}),
  beat(46, {type: 'send', id: 't11', no: 11, userId: 'u11', user: '按上面的方案开始改吧'}),
  beat(12, {
    type: 'reply',
    turnId: 't11',
    id: 'a11-0',
    block: {kind: 'text', lines: ['先改标记按钮的顺序。']},
  }),
  beat(12, {
    type: 'reply',
    turnId: 't11',
    id: 'a11-1',
    block: {kind: 'tool', lines: ['edit_file  ContextCompare.tsx']},
  }),
  beat(12, {
    type: 'reply',
    turnId: 't11',
    id: 'r11-2',
    block: {kind: 'tool_result', lines: ['已替换 3 处']},
  }),
  beat(58, {
    type: 'reply',
    turnId: 't11',
    id: 'a11-3',
    block: {kind: 'text', lines: ['保留 → 排除 → 简写，和 MessageNav 对齐了。']},
  }),
  beat(46, {type: 'send', id: 't12', no: 12, userId: 'u12', user: '再补一个回底箭头'}),
  beat(54, {
    type: 'reply',
    turnId: 't12',
    id: 'a12-0',
    block: {kind: 'text', lines: ['箭头只在取消吸底后出现，点它恢复吸底。']},
  }),
  beat(46, {type: 'send', id: 't13', no: 13, userId: 'u13', user: '窗口默认改成前移两轮'}),
  beat(74, {
    type: 'reply',
    turnId: 't13',
    id: 'a13-0',
    block: {kind: 'text', lines: ['默认 from = 总轮数 - 2，只留最近两轮原文。']},
  }),

  // ── 超长上下文：排除至此 → 简写至此
  beat(70, {type: 'render', on: true}, {
    target: 'toggle-only',
  }),
  beat(80, {type: 'scroll', to: 'u1'}),
  beat(110, {type: 'windowFrom', turnId: 't10'}, {
    target: 'win-from',
  }),
  beat(80, {type: 'scroll', to: 'u11'}),
  beat(140, {type: 'windowSummarize', turnId: 't13'}, {
    target: 'win-brief',
  }),

  // ── 有条不能丢：退出来手动保留
  beat(80, {type: 'render', on: false}, {
    target: 'toggle-only',
  }),
  beat(70, {type: 'scroll', to: 'u4'}),
  beat(110, {type: 'markTurn', turnId: 't5', mark: 'keep'}, {
    target: 'u5-keep',
  }),
]);

export const CONTEXT_DEMO_FRAMES = STORY.frames;

/** 鼠标脚本和动作同源：起点、延时都由 Story 算 */
const STEPS: ClickStep[] = STORY.cursor();

const clamp = {extrapolateLeft: 'clamp', extrapolateRight: 'clamp'} as const;

// ---------------------------------------------------------------- 场景

export const ContextDemo: React.FC = () => {
  const frame = useCurrentFrame();

  const cursor = useClickCursor(STEPS, {x: 1250, y: 830});

  const state = STORY.state(frame);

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
          <ContextCompare state={state} time={frame} cursor={cursor} />
        </div>

        <ClickCursor state={cursor} />
      </div>

      {/* 字幕统一走底部带子，不再挤在标题栏右边（那里会被组件本体压住） */}
      <StorySfx story={STORY} />
    </AbsoluteFill>
  );
};
