import React from 'react';
import {AbsoluteFill, interpolate, useCurrentFrame} from 'remotion';
import {COLOR, EASE, FONT} from '../theme';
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
// 画面 = f(flow, time)：
//   flow  动作流：消息内容、id、生效帧都写在里面
//   time  当前帧 → 取 flow 的前缀 → replay 出状态
// 鼠标动画的 target 和 action 写在同一条里，不会出现「点了但状态没变」。

// ---------------------------------------------------------------- 动作流

/**
 * 每个动作只写「持续多久」，绝对帧由累加得出。
 * dur = 从这条动作开始，到下一次动作之间的帧数；最后一条的 dur 计入片尾。
 * 带 target 的动作 dur 不要小于 CLICK_SETTLE(54)，否则鼠标还没按下，下一条就开始了。
 */
type Beat = Omit<TimedAction, 'at'> & {dur: number};

const BEATS: Beat[] = [
  // 默认就在渲染视图：只显示会进上下文的消息
  {dur: 20, action: {type: 'render', on: true}},

  // ── 轮 1-5：调查 → 确认方案 → 开始开发，一条条长出来
  {dur: 46, action: {type: 'send', id: 't1', no: 1, userId: 'u1', user: '把首页标题改成「开始对话」'}},
  {dur: 12, action: {type: 'reply', turnId: 't1', id: 'a1-0', block: {kind: 'tool', lines: ['read_file  frontend/src/pages/Home.vue']}}},
  {dur: 12, action: {type: 'reply', turnId: 't1', id: 'r1-1', block: {kind: 'tool_result', lines: ['读取成功，1.2KB']}}},
  {dur: 40, action: {type: 'reply', turnId: 't1', id: 'a1-2', block: {kind: 'text', lines: ['标题改好了，顺手把字号统一成 h1。']}}},

  {dur: 46, action: {type: 'send', id: 't2', no: 2, userId: 'u2', user: '看看组件目录里都有什么'}},
  {dur: 12, action: {type: 'reply', turnId: 't2', id: 'a2-0', block: {kind: 'tool', lines: ['list_dir  frontend/src/components']}}},
  {dur: 12, action: {type: 'reply', turnId: 't2', id: 'r2-1', block: {kind: 'tool_result', lines: ['12 个文件']}}},
  {dur: 40, action: {type: 'reply', turnId: 't2', id: 'a2-2', block: {kind: 'text', lines: ['导航、消息、输入框都在，另有三个弹层。']}}},

  {dur: 46, action: {type: 'send', id: 't3', no: 3, userId: 'u3', user: 'NavPanel 的边框调淡一点'}},
  {dur: 12, action: {type: 'reply', turnId: 't3', id: 'a3-0', block: {kind: 'text', lines: ['好，先看当前值。']}}},
  {dur: 12, action: {type: 'reply', turnId: 't3', id: 'a3-1', block: {kind: 'tool', lines: ['edit_file  NavPanel.css']}}},
  {dur: 12, action: {type: 'reply', turnId: 't3', id: 'r3-2', block: {kind: 'tool_result', lines: ['已替换 1 处']}}},
  {dur: 38, action: {type: 'reply', turnId: 't3', id: 'a3-3', block: {kind: 'text', lines: ['边框换成 --border-soft，对比降下来了。']}}},

  {dur: 46, action: {type: 'send', id: 't4', no: 4, userId: 'u4', user: '跑一下类型检查，再清掉旧产物'}},
  {dur: 12, action: {type: 'reply', turnId: 't4', id: 'a4-0', block: {kind: 'tool', lines: ['run_command  npx tsc --noEmit']}}},
  {dur: 12, action: {type: 'reply', turnId: 't4', id: 'r4-1', block: {kind: 'tool_result', lines: ['0 error']}}},
  {dur: 12, action: {type: 'reply', turnId: 't4', id: 'a4-2', block: {kind: 'tool', lines: ['run_command  rm -rf dist'], danger: true}}},
  {dur: 12, action: {type: 'reply', turnId: 't4', id: 'r4-3', block: {kind: 'tool_result', lines: ['dist 已清空']}}},
  {dur: 46, action: {type: 'reply', turnId: 't4', id: 'a4-4', block: {kind: 'text', lines: ['类型干净，产物也清了。']}}},

  {dur: 46, action: {type: 'send', id: 't5', no: 5, userId: 'u5', user: '给 README 补一段用法'}},
  {dur: 74, action: {type: 'reply', turnId: 't5', id: 'a5-0', block: {kind: 'text', lines: ['补了「三分钟上手」一节，和正文风格对齐。']}}},

  // ── 光标移入助手消息：先简写一张工具卡，再删掉一条
  {dur: 100, target: 'a4-0-summarize', action: {type: 'markMsg', id: 'a4-0', mark: 'summarize'}},
  {dur: 100, target: 'a4-2-exclude', action: {type: 'markMsg', id: 'a4-2', mark: 'exclude'}},

  // ── 视角拉到全局，再对整轮下手
  {dur: 80, action: {type: 'scroll', to: 'u1'}},
  {dur: 100, target: 'u2-summarize', action: {type: 'markTurn', turnId: 't2', mark: 'summarize'}},
  {dur: 100, target: 'u3-exclude', action: {type: 'markTurn', turnId: 't3', mark: 'exclude'}},

  // ── 退出渲染视图：消失的都回来，标记还留着
  {dur: 70, target: 'toggle-only', action: {type: 'render', on: false}},
  {dur: 90, target: 'scroll-bottom', action: {type: 'stick'}},

  // ── 五轮开发疑问（事后证明不需要进上下文）
  {dur: 46, action: {type: 'send', id: 't6', no: 6, userId: 'u6', user: '这个项目用什么构建工具？'}},
  {dur: 34, action: {type: 'reply', turnId: 't6', id: 'a6-0', block: {kind: 'text', lines: ['Vite + TypeScript，Rust 侧单独 cargo。']}}},
  {dur: 46, action: {type: 'send', id: 't7', no: 7, userId: 'u7', user: 'ContextCompare 每帧 replay 会不会卡？'}},
  {dur: 34, action: {type: 'reply', turnId: 't7', id: 'a7-0', block: {kind: 'text', lines: ['动作不到 50 条，filter + reduce 是微秒级。']}}},
  {dur: 46, action: {type: 'send', id: 't8', no: 8, userId: 'u8', user: 'CLICK_SETTLE 为什么是 54 帧？'}},
  {dur: 34, action: {type: 'reply', turnId: 't8', id: 'a8-0', block: {kind: 'text', lines: ['光标移动 42 帧、按下 12 帧，正好落到按钮上。']}}},
  {dur: 46, action: {type: 'send', id: 't9', no: 9, userId: 'u9', user: 'stick 和 scrollTo 为什么不能合成一个？'}},
  {dur: 34, action: {type: 'reply', turnId: 't9', id: 'a9-0', block: {kind: 'text', lines: ['一个是永远跟最新，一个是停在某处，语义不同。']}}},
  {dur: 46, action: {type: 'send', id: 't10', no: 10, userId: 'u10', user: '审核结果为什么放 state 不放数据？'}},
  {dur: 74, action: {type: 'reply', turnId: 't10', id: 'a10-0', block: {kind: 'text', lines: ['数据是历史记录，state 是这一帧的选择。']}}},

  // ── 导航里按住拖动，一次选中这五轮，批量排除
  {dur: 90, target: 'nav-t6', action: {type: 'select', key: 't6'}},
  {
    dur: 62,
    target: 'nav-t6',
    dragTo: 'nav-t10',
    action: {type: 'dragSelect', keys: ['t6', 't7', 't8', 't9', 't10']},
  },
  {dur: 98, target: 'bulk-exclude', action: {type: 'bulk', mark: 'exclude'}},

  // ── 其中两轮后来发现问题，直接改判保留
  {dur: 70, action: {type: 'scroll', to: 'u6'}},
  {dur: 100, target: 'u7-keep', action: {type: 'markTurn', turnId: 't7', mark: 'keep'}},
  {dur: 70, action: {type: 'scroll', to: 'u9'}},
  {dur: 70, target: 'u9-keep', action: {type: 'markTurn', turnId: 't9', mark: 'keep'}},

  // ── 继续往下开发
  {dur: 80, target: 'scroll-bottom', action: {type: 'stick'}},
  {dur: 46, action: {type: 'send', id: 't11', no: 11, userId: 'u11', user: '按上面的方案开始改吧'}},
  {dur: 12, action: {type: 'reply', turnId: 't11', id: 'a11-0', block: {kind: 'text', lines: ['先改标记按钮的顺序。']}}},
  {dur: 12, action: {type: 'reply', turnId: 't11', id: 'a11-1', block: {kind: 'tool', lines: ['edit_file  ContextCompare.tsx']}}},
  {dur: 12, action: {type: 'reply', turnId: 't11', id: 'r11-2', block: {kind: 'tool_result', lines: ['已替换 3 处']}}},
  {dur: 58, action: {type: 'reply', turnId: 't11', id: 'a11-3', block: {kind: 'text', lines: ['保留 → 排除 → 简写，和 MessageNav 对齐了。']}}},
  {dur: 46, action: {type: 'send', id: 't12', no: 12, userId: 'u12', user: '再补一个回底箭头'}},
  {dur: 54, action: {type: 'reply', turnId: 't12', id: 'a12-0', block: {kind: 'text', lines: ['箭头只在取消吸底后出现，点它恢复吸底。']}}},
  {dur: 46, action: {type: 'send', id: 't13', no: 13, userId: 'u13', user: '窗口默认改成前移两轮'}},
  {dur: 74, action: {type: 'reply', turnId: 't13', id: 'a13-0', block: {kind: 'text', lines: ['默认 from = 总轮数 - 2，只留最近两轮原文。']}}},

  // ── 超长上下文：排除至此 → 简写至此
  {dur: 70, target: 'toggle-only', action: {type: 'render', on: true}},
  {dur: 80, action: {type: 'scroll', to: 'u1'}},
  {dur: 110, target: 'win-from', action: {type: 'windowFrom', turnId: 't10'}},
  {dur: 80, action: {type: 'scroll', to: 'u11'}},
  {dur: 140, target: 'win-brief', action: {type: 'windowSummarize', turnId: 't13'}},

  // ── 有条不能丢：退出来手动保留
  {dur: 80, target: 'toggle-only', action: {type: 'render', on: false}},
  {dur: 70, action: {type: 'scroll', to: 'u4'}},
  {dur: 110, target: 'u5-keep', action: {type: 'markTurn', turnId: 't5', mark: 'keep'}},
];

/** 时长累加成绝对帧：at 不手写，插一条不会影响后面的下标 */
const FLOW: TimedAction[] = (() => {
  let at = 0;
  return BEATS.map(({dur, ...rest}) => {
    const e: TimedAction = {...rest, at};
    at += dur;
    return e;
  });
})();

/** 全片长度 = 所有时长之和 */
export const CONTEXT_DEMO_FRAMES = BEATS.reduce((sum, b) => sum + b.dur, 0);

/** 鼠标脚本：凡带 target 的动作都对应一次点击 / 拖动 */
const STEPS: ClickStep[] = FLOW.flatMap((e, i) => {
  if (!e.target) return [];
  const next = FLOW[i + 1]?.at ?? e.at + 90;
  return [{from: e.at, duration: Math.max(60, next - e.at), target: e.target, dragTo: e.dragTo}];
});

/** 字幕：按帧排在动作之后，顺序照 DESIGN 的叙述 */
const NOTES: {at: number; text: string}[] = [
  {at: 0, text: '左：你看到的完整记录　右：真的发出去的 messages'},
  {at: 620, text: '光标移入助手消息——简写、删除按钮浮出来'},
  {at: 674, text: '点「简写」——整张工具卡压成一行'},
  {at: 774, text: '点「删除」——这条从此不进上下文'},
  {at: 820, text: '视角拉到全局：这样的过程消息还有好几屏'},
  {at: 954, text: '点用户消息的「简写」——整轮塌成一个简写块'},
  {at: 1054, text: '点另一轮的「删除」——整轮直接消失'},
  {at: 1154, text: '退出渲染视图——消失的消息全回来了，标记还在'},
  {at: 1224, text: '回到最新，继续往下开发'},
  {at: 1260, text: '五轮开发疑问——它们不需要占上下文'},
  {at: 1790, text: '在导航里按住第 6 行，往下拖到第 10 行'},
  {at: 1900, text: '五轮一次选中，点批量「排除」'},
  {at: 1950, text: '其中两轮后来发现问题，直接改判「保留」'},
  {at: 2340, text: '继续往下开发'},
  {at: 2754, text: '打开渲染视图：上下文只留窗口内的消息'},
  {at: 2904, text: '「排除至此」——前面整段消失'},
  {at: 3040, text: '再往后「简写至此」——只留摘要'},
  {at: 3234, text: '有一条不能丢——先退出渲染视图'},
  {at: 3330, text: '选中它点「保留」——手动标记盖过窗口'},
];

const clamp = {extrapolateLeft: 'clamp', extrapolateRight: 'clamp'} as const;

// ---------------------------------------------------------------- 场景

export const ContextDemo: React.FC = () => {
  const frame = useCurrentFrame();

  const cursor = useClickCursor(STEPS, {x: 1250, y: 830});

  // 字幕跟着帧走：取最后一条已到点的说明
  const caption = NOTES.filter((n) => n.at <= frame).pop()?.text ?? '';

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
