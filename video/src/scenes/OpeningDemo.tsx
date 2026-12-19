// 第 1 镜：全片一条 story，一个文件装完。
//
// 段落顺序（往下追加即可，不用回头改帧）：
//   ① 提需求 → 调查 → N 轮沟通 → 确认方案
//   ② 上下文清一遍：整轮简写 + 整轮排除 → 开始开发
//   ③ 方向确认：五轮问答，问的是「做得对不对」不是「做得好不好」
//   ④ 这五轮确认完就没用了 —— 导航里拖动多选，整批排除
//   ⑤ 手动的魅力：一次问五件事 vs 分开问五件事（连续指令摘要，给后面讲流用）
//   ⑥ 超长上下文：排除至此 / 简写至此 / 退出渲染 → 选中 → 保留
//      （DESIGN 第 15–17 行）
//   ⑦ 输入区：从底下长出来 → 开始节点摆待选 → 点一条 → 链路推两格 → 点开流图
//
// 组装只有一条路：往 STORY 的 steps 末尾追加。鼠标路径由 makeStory 从
// 带 target / dragTo 的 step 自动算出来，不再手写绝对帧。

import React from 'react';
import {AbsoluteFill, interpolate, useCurrentFrame} from 'remotion';
import {ContextCompare} from '../components/ContextCompare';
import {ContextUsage, makeUsage} from '../components/ContextUsage';
import {contextUsage} from '../components/contextActions';
import {FlowModal, PAN_MAX} from '../components/FlowModal';
import {GRAPH_W} from '../components/flowGraph';
import {StorySfx} from '../components/StorySfx';
import {SPARSE_SFX} from '../sfxTrack';
import {CANVAS_ID, ClickCursor, targetBox, useClickCursor} from '../components/ClickCursor';
import {DragCursor, useDragCursor} from '../components/DragCursor';
import {EMPTY_STATE, reduce} from '../components/contextActions';
import type {Action, ContextState} from '../components/contextActions';
import {COLOR, EASE, FONT, HEIGHT, SIZE, WIDTH} from '../theme';
import {card, camera, click, drag, makeStory, pause as hold, type ActionDef, type Step} from '../timeline/timeline';
import {clickSpans} from '../timeline/click';

// 拖动多选：过程由渲染层逐行点亮，抬手由 dragSelect 一次性落定。

/** 这一段要选中的四轮 */
const NAV_KEYS = ['t5', 't6', 't7', 't8'];

type Extra = {target?: string; dragTo?: string; hold?: number};

/** 一个动作 + 它的时长（带 hold 就把停顿并进 frames） */
const beat = (frames: number, a: Action, extra: Extra = {}): Step<Action> => {
  const {hold: h, ...rest} = extra;
  return {frames: frames + (h ?? 0), ...a, ...rest};
};

/** 同帧连做两件事（开渲染视图 + 立刻滚过去） */
const now = (action: Action): Step<Action> => ({frames: 0, ...action});

// ---------------------------------------------------------------- 打字机

/** 打字速度：每字 2 帧（30fps 下约每秒 15 字） */
const TYPE_CPF = 2;
/** 一条消息打完要多久：打字 len*2 帧，留 8 帧停在全文上再发 */
const typeFrames = (text: string) => Math.max(12, Math.round(text.length * TYPE_CPF) + 8);
/** 输入框里逐字打这条消息。不进消息列表，只是打字动画 */
const typeStep = (user: string): Step<Action> => beat(typeFrames(user), {type: 'typing', user});
/** 打完才真正发出去：消息进列表，14 帧淡入 */
const sendStep = (
  turnId: string,
  no: number,
  userId: string,
  user: string,
  frames = 14,
): Step<Action> => beat(frames, {type: 'send', id: turnId, no, userId, user});

// ---------------------------------------------------------------- 五件事

/** 一次性问的五条 —— 和分开问的是同一组，一个字不改 */
const FIVE = [
  '改了哪些文件',
  '遇到什么问题',
  '关键决策点',
  '总共写了多少代码',
  '还有什么没做完',
];

/** 一轮问答：用户一句 + 助手一段。两边的 dur 分开给，语气快慢不一样 */
const qa = (
  turnId: string,
  no: number,
  userId: string,
  user: string,
  lines: string[],
  extra: {type?: boolean} = {},
): Step<Action>[] => {
  const msgId = `a${no}-0`;
  const userSteps = extra.type
    ? [typeStep(user), sendStep(turnId, no, userId, user)]
    : [beat(20, {type: 'send', id: turnId, no, userId, user})];
  return [
    ...userSteps,
    beat(20, {type: 'reply', turnId, id: msgId, block: {kind: 'text', lines}}),
  ];
};

// ---------------------------------------------------------------- 流程跑起来
//
// 节点执行和对话是同一件事：每走完一格，消息列表里就得多一条。
//   send_command 节点 → qa()：用户说一句 + 助手回一句
//   tool_call 节点    → 往当前那轮里插一张工具卡
// 不是光把流程行往前推。

/** 工具节点执行：往当前那轮里插一张工具卡 */
const flowTool = (turnId: string, id: string, line: string): Step<Action> =>
  beat(40, {type: 'reply', turnId, id, block: {kind: 'tool', lines: [line]}});

/** 这一格跑完，沿链路往前推一格 */
const flowNext = (): Step<Action> => beat(30, {type: 'advance'});

/**
 * 字幕：「流程走完了 —— 但还没有完…」。
 * 它是一步独立的步骤（type: 'caption'），自己占满本步的 frames ——
 * 走完才轮到拉镜头，字不会被镜头那一下盖掉。
 */
const CAPTION_FADE = 24;
const CAPTION_TEXT = '流程走完了后回到用户对话节点，你可以自由对话或者选择继续某个自动分支流';
/** 字幕这一整步多长（含淡入淡出） */
const CAPTION_FRAMES = 80;

/**
 * 流程弹窗里的横向滑动：**一格一格跳，不匀速滑**。
 * 匀速滑时中段掠得最快，节点全糊在一起看不清；跳着走每格都停得住。
 *   每格 = 停 STEP_HOLD 帧 → 蹦 STEP_JUMP 帧（ease-out，不是线性）
 * 一格 = 一列 = COL_X 像素。格数由 GRAPH_W / COL_X 算出来，不写死。
 *
 * 这几个数写在 story 之前：modalPan 那一步的 frames 要从它算，
 * 不能再手写一个数 —— 两处对不上时间线就会截断。
 */
const COL_X = 720;      // 列距（flowGraph.ts 里 colX 的步长）
const STEP_HOLD = 20;   // 每格停多少帧（看字）
const STEP_JUMP = 6;    // 蹦过去走多少帧
const STEP_FRAMES = STEP_HOLD + STEP_JUMP;
const STEP_COLS = Math.ceil(GRAPH_W / COL_X);      // 一共几格
/** 弹窗横向滑完一共要多少帧 */
const SCROLL_FRAMES = STEP_COLS * STEP_FRAMES;

export const OPENING_DEFS: Partial<Record<Action['type'], ActionDef<Action>>> = {};

export const OPENING_STORY = makeStory<ContextState, Action>(
  EMPTY_STATE,
  reduce,
  OPENING_DEFS,
  [
  // ═══════════════════════════ ① 提需求 → 定方案

  beat(
    20,
    {
      type: 'send',
      id: 't1',
      no: 1,
      userId: 'u1',
      user: '设置页想加一个深色模式开关，现在只能跟着系统走。',
    },
  ),
  // 真实场景几百次调用，这里只演「它在自己干活」，不逐条画
  beat(70, {type: 'work', turnId: 't1', count: 137, span: 45}),
  beat(
    20,
    {
      type: 'reply',
      turnId: 't1',
      id: 'a1-0',
      block: {
        kind: 'text',
        lines: [
          '情况摸清了，能改。先定一件事：这个开关存哪？只存本地，还是登录用户要跟账号走？',
        ],
      },
    },
  ),
  beat(
    20,
    {
      type: 'send',
      id: 't2',
      no: 2,
      userId: 'u2',
      user: '存 localStorage，登录的用户要同步到后端。',
    },
  ),
  beat(
    20,
    {type: 'reply', turnId: 't2', id: 'a2-0', block: {kind: 'text', lines: ['那后端得加一个字段，这次一起改？']}},
  ),
  beat(
    20,
    {type: 'send', id: 't3', no: 3, userId: 'u3', user: '先只做前端，后端下个版本再说。'},
  ),
  beat(
    20,
    {
      type: 'reply',
      turnId: 't3',
      id: 'a3-0',
      block: {
        kind: 'text',
        lines: [
          '方案：',
          '① 新增 useTheme，读系统偏好，可手动覆盖',
          '② 三处硬编码改成 CSS 变量',
          '③ localStorage 持久化',
          '④ 后端同步留 TODO，下个版本接',
        ],
      },
    },
  ),

  card('方案定了，调查的过程该从上下文里清出去', 60, {id: 'card-1'}),

  // ═══════════════════════════ ② 上下文清一遍
  // 进渲染视图：只显示会进上下文的消息。窗口两端都是 0，此刻画面还不该变
  now({type: 'render', on: true}),
  now({type: 'scroll', to: 'u1'}),
  hold(20),
  click('u1-summarize', {
    id: 'click-u1',
    hoverClass: 'ctx-chip--hover',
    pressClass: 'ctx-chip--pressed',
  }),
  beat(30, {type: 'markTurn', turnId: 't1', mark: 'summarize'}),
  now({type: 'scroll', to: 'u2'}),
  hold(20),
  click('u2-exclude', {
    id: 'click-u2',
    hoverClass: 'ctx-chip--hover',
    pressClass: 'ctx-chip--pressed',
  }),
  hold(20),
  beat(10, {type: 'markTurn', turnId: 't2', mark: 'exclude'}),
  beat(20, {type: 'send', id: 't4', no: 4, userId: 'u4', user: '按这个方案开始开发吧。'}, {
    // 不在这里停：下面几段消息会一直往上长，先恢复吸底跟上去
    hold: 0,
  }),
  // 恢复吸底：后面新增的消息自动贴着底部走，不用每步手动 scroll
  now({type: 'stick'}),

  // ═══════════════════════════ ③ 方向确认：问五轮
  //
  // 这五轮问的不是「产出怎么样」，是「做得对不对」：
  // 方向偏没偏、有没有冗余、留没留技术债、改动面会不会伤到别处。
  // 问完发现都对，那这五轮本身就没有留在上下文里的理由了（下一段删掉）。

  beat(70, {type: 'work', turnId: 't4', count: 18, span: 60}, {
    hold: 20,
  }),

  ...qa('t5', 5, 'u5', '先说方向：这么做对吗？', [
    '对。需求是「跟系统走，也能手动覆盖」',
    'useTheme 先读 localStorage，没有再读 prefers-color-scheme',
    '两条路径都在，原来的行为一点没动',
  ]),

  ...qa('t6', 6, 'u6', '有没有冗余代码？', [
    '没有。三处硬编码换成变量后，旧的颜色定义删干净了',
    'Setting.vue 里没留旧的 v-if 分支',
  ]),

  ...qa('t7', 7, 'u7', '有没有留下技术债？', [
    '一处：后端同步只留了 TODO，字段名都还没定',
    '其余没有 —— 没为了赶进度先写死值',
  ]),

  ...qa('t8', 8, 'u8', '改动面多大？会影响别的页面吗？', [
    '3 个文件，186 行。Setting.vue 只多了一个开关',
    'variables.css 的新变量都带 --lumina- 前缀，撞不到别的组件',
  ]),

  // 这五轮只是「确认做得对不对」，信息已经拿到 —— 它们不必留在上下文里。
  // 字卡点题，下一段立刻演示怎么整批删掉。
  card('和后续工作无关的对话，不必留在上下文里', 60, {id: 'card-qa'}),

  // ═══════════════════════════ ④ 这五轮不用留在上下文里

  now({type: 'nav', on: true}),
  // 停够：导航出现后要让观众看清整个界面，再开始推镜头
  hold(80),
  // 按住 nav-t5，往下拖到 nav-t8 —— 四轮一起选中
  drag('nav-t5', 'nav-t8', {id: 'drag', keys: NAV_KEYS}),
  click('bulk-exclude', {id: 'click-bulk', hoverClass: 'action-chip--hover'}),
  beat(50, {type: 'bulk', mark: 'exclude'}),
  now({type: 'stick'}),

  // ═══════════════════════════ ⑤ 手动的魅力：连续指令摘要
  //
  // 同一件事问五遍，一次塞过去 vs 分开问。
  // 这一段留给后面讲「流」时用：连续五个指令节点就是这个形状。

  beat(
    40,
    {
      type: 'send',
      id: 't10',
      no: 10,
      userId: 'u10',
      user: ['干完了，帮我总结一下：', ...FIVE.map((x, i) => `${i + 1}. ${x}`)].join('\n'),
    },
  ),
  beat(
    40,
    {
      type: 'reply',
      turnId: 't10',
      id: 'a10-0',
      block: {
        kind: 'text',
        lines: [
          '这次改动涉及几个文件，主要完成了方案里的功能。',
          '过程中修复了一些问题，也做了一些必要的取舍。',
          '代码量大概几百行，核心逻辑都在预期内。',
          '还有部分细节待后续完善。',
        ],
      },
    },
  ),

  // ── 同一件事，分开问
  ...qa('t11', 11, 'u11', '先说第一个：改了哪些文件？', [
    '① useTheme.ts —— 新建，读系统偏好 + localStorage',
    '② Setting.vue —— 加开关，接 useTheme',
    '③ variables.css —— 三处硬编码颜色换成变量',
  ]),

  ...qa('t12', 12, 'u12', '第二个：过程中遇到什么问题？', [
    '① 开关切换后刷新退回系统配色 —— useTheme 在 onMounted 才读 localStorage，提到模块顶层解决',
    '② variables.css 变量名和旧代码冲突 —— 加 --lumina- 前缀',
  ]),

  ...qa('t13', 13, 'u13', '第三个：关键决策点有哪些？', [
    '① 用 CSS 变量不用 class —— 三处硬编码散在组件里，主题切换不该触发重渲染',
    '② 后端同步留 TODO —— 字段没定，先不动接口',
  ]),

  ...qa('t14', 14, 'u14', '第四个：总共写了多少代码？', [
    '新增 186 行，删除 42 行，3 个文件',
    'useTheme.ts 96 行 / Setting.vue 58 行 / variables.css +32 −42',
  ]),

  ...qa('t15', 15, 'u15', '最后一个：还有什么没做完？', [
    '① 后端同步没接 —— users.settings 字段下版本加',
    '② 深色下 icon.png 还是深色描边，要出浅色版',
  ]),

  // ═══════════════════════════ ⑥ 超长上下文：排除至此 / 简写至此 / 保留
  //
  // DESIGN 第 15–17 行。轮到十几轮、一屏装不下的时候，逐个点太慢 ——
  // 直接在导航里指一个位置，窗口一刀切过去，外面的全部失效。

  hold(20),

  // ── ① 排除至此：指一个位置，它前面的全不进上下文
  now({type: 'select', key: 't12'}),
  click('win-from', {id: 'click-from'}),
  beat(45, {type: 'windowFrom', turnId: 't12'}),
  // 点完把选中放掉，别让高亮赖在导航里
  now({type: 'select', key: null}),
  // 视野交给消息列表：看窗口外的消息一条条消失
  now({type: 'scroll', to: 'u13'}),
  hold(10),
  now({type: 'stick'}),

  // ── ② 简写至此：再指一个位置，中间那段压成一行
  now({type: 'select', key: 't14'}),
  click('win-brief', {id: 'click-brief'}),
  beat(45, {type: 'windowSummarize', turnId: 't14'}),
  now({type: 'select', key: null}),
  now({type: 'scroll', to: 'u14'}),
  hold(10),
  now({type: 'stick'}),

  // ── ③ 退出渲染模式：全部消息带着标记回来，这两条要一条条点「保留」
  click('toggle-only', {id: 'click-toggle-off'}),
  beat(50, {type: 'render', on: false}),
  // 刚被窗口排除的那两条：翻到它们，一条条捞回来
  now({type: 'scroll', to: 'u11'}),
  hold(10),
  click('u11-keep', {id: 'click-u11', hoverClass: 'ctx-chip--hover', pressClass: 'ctx-chip--pressed'}),
  beat(50, {type: 'markTurn', turnId: 't11', mark: 'keep'}),
  click('u12-keep', {id: 'click-u12', hoverClass: 'ctx-chip--hover', pressClass: 'ctx-chip--pressed'}),
  beat(50, {type: 'markTurn', turnId: 't12', mark: 'keep'}),

  // ── ④ 切回渲染模式：验一下这两条是不是真的留在了上下文里
  click('toggle-only', {id: 'click-toggle-on'}),
  beat(20, {type: 'render', on: true}),

  // ── 幕间：这一段到此收住，下一段点题。画面整个清空，只留一句话。
  // 不开 action —— 它不属于故事内容，节奏全靠 dur 撑着，别再缩短。

  // ═══════════════════════════ ⑦ 输入区：把流程接住
  //
  // 这一镜到这儿收尾，下一镜是流视图。中间这一步是把手放回键盘：
  // 输入区长出来 → 流程从开始节点起，它是 user_talk，一出场就摆待选 →
  // 点一条 → 流程往下走，流程行换成这条分支的链路，一格一格推

  // 底下本来什么都没有，输入区长出来的那一刻，画面才回到「对话」本身
  {...beat(40, {type: 'inputBar', on: true}), id: 'input-bar'},

  // 底下是输入框了，先把消息吸回最新一条，再动流程
  beat(50, {type: 'stick'}),

  // 点一条 —— 流程从这儿往下走，待选收起，换成这条分支的链路
  click('choice-s1', {id: 'click-s1', hoverClass: 'ctx-flowchoice--hover', pressClass: 'ctx-flowchoice--pressed'}),
  beat(46, {type: 'pickChoice', id: 's1'}),

  // ── 链路上每一格都和消息对上：send_command 发一轮，tool_call 插一张工具卡。
  //    一格跑完，才往前推一格

  ...qa('t16', 16, 'u16', '改了哪些文件？', [
    '① src/composables/useTheme.ts —— 新建：读系统偏好 + localStorage',
    '② src/views/Setting.vue —— 加开关，接上 useTheme',
    '③ src/styles/variables.css —— 三处硬编码颜色换成变量',
  ]),
  flowNext(),

  ...qa('t17', 17, 'u17', '过程中遇到什么问题？', [
    '① 开关切完一刷新就退回系统配色 —— useTheme 的 onMounted 才读 localStorage，挪到模块顶层解决',
    '② variables.css 的新变量名和旧代码撞了 —— 统一加 --lumina- 前缀',
  ]),
  flowNext(),

  ...qa('t18', 18, 'u18', '关键决策点有哪些？', [
    '① 用 CSS 变量不用 class —— 三处硬编码散在组件里，主题切换不该触发重渲染',
    '② 后端同步先留 TODO —— 字段没定，接口先不动',
  ]),
  flowNext(),

  ...qa('t19', 19, 'u19', '总共写了多少代码？', [
    '新增 186 行，删除 42 行，3 个文件',
    'useTheme.ts 96 行 / Setting.vue 58 行 / variables.css +32 −42',
  ]),
  flowNext(),

  ...qa('t20', 20, 'u20', '还有什么没做完？', [
    '① 后端同步没接 —— users.settings 字段下个版本加',
    '② 深色下 icon.png 还是深色描边，要出浅色版',
  ]),
  flowNext(),

  // ── 三个工具节点：它不问你，自己跑
  flowTool('t20', 'a20-1', 'run_command  git status --short'),
  flowNext(),
  flowTool('t20', 'a20-2', 'run_command  npm run build'),
  flowNext(),
  flowTool('t20', 'a20-3', 'run_command  npm run test'),
  flowNext(),

  ...qa('t21', 21, 'u21', '把这次改动收个尾', [
    '改动集中在深色模式这一条线，方案里那几件事都落地了',
    '遗留两条：后端同步、浅色描边 —— 已经记进待办',
  ]),

  // ── 流程走完了 —— 但还没完
  //
  // 最后这一步（最终总结）走完，末端节点没有出边，流程**自动回到开始节点**。
  // 回去那一刻待选卡片重新摆出来 —— 这就是「人控制下一步」的入口。
  // 先推镜头（让观众盯住底部那一行），再让它发生，字幕点题，然后拉回来。
  camera('push', 36, {id: 'cam-loop'}),
  hold(20),
  {...beat(30, {type: 'advance'}), id: 'adv-loop'},
  // 先让画面变完：待选卡片摆出来，停一下给观众看清
  // 字幕是一步独立的步骤 —— 它自己占满 frames，走完才轮到拉镜头
  // （否则字会被拉镜头那一下盖过去）
  {...beat(CAPTION_FRAMES, {type: 'caption', text: CAPTION_TEXT}), id: 'caption-loop'},
  camera('pull', 36, {id: 'cam-loop'}),
  hold(10),

  // ── 最后：点流程行开头的编辑按钮，把整张流图打开
  click('flow-edit', {id: 'click-flow-edit'}),
  beat(26, {type: 'flowModal', on: true}),
  // 先在最左边停一下，再往右跳：图比弹窗宽，一格一格跳着看完
  beat(SCROLL_FRAMES, {type: 'modalPan'}),
  hold(10),
], {
  // 节拍对齐：send / advance 踩 BGM 鼓点网格（15 帧 = 0.5s @120BPM）。
  // phase=0：OpeningDemo 是 main 主题段的第一章，段首即网格 0。
  // pickChoice 也要算 —— 它的 cue 名是 advance（sfxTrack 里映射），
  // 但 step 的 type 是 pickChoice，所以两边都得列。
  grid: 15,
  keyTypes: ['send', 'advance', 'pickChoice'],
  phase: 0,
});

/** 片长由 story 自己决定；timeline 里写死一个不小于它的值 */
export const OPENING_DEMO_FRAMES = OPENING_STORY.frames;

/**
 * 用量时间表：从 story 的 state 派生，和画面同一份数据。
 * 逐帧扫一遍，凡是数字动过的帧都记一条 —— 点简写/排除的那一帧上有，
 * work 阶段每帧也都有（所以那一段数字会一直往上窜）。
 */
const USAGE = makeUsage((t) => OPENING_STORY.state(t), OPENING_DEMO_FRAMES);

// ---------------------------------------------------------------- 镜头时间点

/** 某类动作发生在第几帧。找不到就返回这个点之后的位置（插值永远到 0） */
const stepAt = (type: Action['type']): number => {
  const i = OPENING_STORY.steps.findIndex((s) => (s as {type?: string}).type === type);
  return i < 0 ? Number.POSITIVE_INFINITY : OPENING_STORY.starts[i];
};

const T_NAV = stepAt('nav');
/** 拖动那一步：click 步骤的起点 */
const T_DRAG = OPENING_STORY.at('drag').from;
/** 点「排除」那一步：click 步骤的起点 */
const T_BULK = OPENING_STORY.at('click-bulk').from;
/** 输入区开始长出来的那一帧 */
const T_INPUT = stepAt('inputBar');
/** 输入区长到位要多久 */
const INPUT_FRAMES = 34;
/** 点开流程弹窗的那一帧（click 步骤的起点） */
const T_MODAL = OPENING_STORY.at('click-flow-edit').from;
/** 弹窗淡入走几帧 */
const MODAL_FRAMES = 14;

/** 推镜头过去 / 收回来，各走多久 */
const PUSH_FRAMES = 36;

/**
 * 字幕那一步的起止（上面的 OPENING_STORY 建好之后才查得到）
 */
const T_CAPTION = OPENING_STORY.at('caption-loop').from;
const CAPTION_END = OPENING_STORY.at('caption-loop').to;

/**
 * 点「排除」之前，把视野往面板底部挪一点。
 *
 * 批量排除那排按钮挂在导航面板最底下，推近后正好被裁在画面外 ——
 * 按钮看不见，光标也就落不到它身上。这里按帧给一段位移，点完退回来。
 *
 * 负值：内容整体上移 = 看见更下面的东西。想要反过来就取正。
 * 世界单位（ctx-root 坐标），屏上还要再乘 ZOOM 和推近倍率。
 */
const PAN_Y = -80;
/** 挪下去 / 退回来，各走多少帧 */
const PAN_FRAMES = 22;
/** bulk 那一步真正按下按钮的帧：click 步骤走完就是按下那一刻 */
const T_BULK_CLICK = OPENING_STORY.at('click-bulk').to;

const CLAMP = {extrapolateLeft: 'clamp', extrapolateRight: 'clamp'} as const;

// ---------------------------------------------------------------- 组件

/**
 * 镜头推近：先把排版容器缩到 1/ZOOM，再放大回 ZOOM。
 * 布局按小视野走，放大后正好铺满 1920×1080 —— 不裁边。
 */
const ZOOM = 1.18;
const VIEW_W = WIDTH / ZOOM;
const VIEW_H = HEIGHT / ZOOM;

/** 光标起点在画布外：前半段不该看见鼠标 */
const REST = {x: WIDTH + 260, y: HEIGHT + 160};

export type OpeningDemoProps = {
  /** 预留：消息列宽度已交给 contextVars.ts 的 SCALES 管 */
  msgWidth?: number;
};

export const OpeningDemo: React.FC<OpeningDemoProps> = () => {
  const frame = useCurrentFrame();

  // 画面 = f(frame)：state 由 story 按帧算，鼠标路径也是 story 算的，
  // 两者同源，不会出现「点了但状态没变」。
  const cursor = useClickCursor(OPENING_STORY);
  const dragCursor = useDragCursor(OPENING_STORY);
  const base = OPENING_STORY.state(frame);

  // 拖动：光标扫到哪一行就选中到那一行。按行的边界判定（行顶边 ≤ 光标 y），
  // 不看时间 —— 光标有快有慢，按时间切会跟画面脱节。
  // 扫到的结果每帧写回 drag 步的 keys，state 里 bulkKeys 就是它。
  const dragStep = OPENING_STORY.at('drag');
  const dragStepObj = OPENING_STORY.steps[dragStep.from === undefined ? 0 : OPENING_STORY.indexOf('drag')] as unknown as {keys?: string[]};
  // 注意是 < 不是 <=：到最后那一帧拖动光标已经消失了（y 会变成 0），
  // 一过滤就把选中的全清空 —— 松手后选区全丢就是这个
  if (frame >= dragStep.from && frame < dragStep.to) {
    dragStepObj.keys = NAV_KEYS.filter((k) => {
      const box = targetBox(`nav-${k}`);
      return box !== null && box.top <= dragCursor.y;
    });
  }
  const state = OPENING_STORY.state(frame);

  // ── 幕间字卡：整屏清空，只留一句。画面、字幕、光标一起让位。
  // 字卡不进 zoom 层：它不属于内容，是两次内容之间的黑场，不该被内容尺度带着走。
  const nowStep = OPENING_STORY.now(frame);
  const CARD_FADE = 12;
  const cardText =
    (nowStep.step as {type?: string; text?: string}).type === 'card'
      ? ((nowStep.step as {text?: string}).text ?? '')
      : '';
  const cardOp =
    (nowStep.step as {type?: string}).type === 'card'
      ? Math.min(
          interpolate(nowStep.d, [0, CARD_FADE], [0, 1], CLAMP),
          interpolate(nowStep.d, [nowStep.dur - CARD_FADE, nowStep.dur], [1, 0], CLAMP),
        )
      : 0;

  // 开场淡入，避免从纯黑直接跳出
  const fadeIn = interpolate(frame, [0, 15], [0, 1], {
    extrapolateLeft: 'clamp',
    extrapolateRight: 'clamp',
  });
  // ── 布局：消息面板先缩到位，导航再出现，然后才推镜头。三拍不能并成一步。
  // 缩小从 nav 之前就开始 —— 那时导航还没渲染，画面是「消息变小、右侧让出空位」
  const ratio = interpolate(
    frame,
    [T_NAV - 46, T_NAV - 6],
    [0, 1],
    {...CLAMP, easing: EASE.inOut},
  );

  // ── 输入区：从 step 起点开始长，34 帧长到位。进度喂给组件，
  // 它只按这个数字裁高度 —— 什么时候展开、展多快，都在这一层说了算
  const inputOpen = interpolate(
    frame,
    [T_INPUT, T_INPUT + INPUT_FRAMES],
    [0, 1],
    {...CLAMP, easing: EASE.inOut},
  );

  // ── 流程弹窗：click 步骤走完（按下那一刻）才真开
  const T_MODAL_CLICK = OPENING_STORY.at('click-flow-edit').to;
  const modalOpen = interpolate(
    frame,
    [T_MODAL_CLICK, T_MODAL_CLICK + MODAL_FRAMES],
    [0, 1],
    CLAMP,
  );

  // ── 弹窗里的横向滑动：起滑帧记在 state 里（modalPan 那个 action）。
  // 格数 / 停多久 / 蹦多久都在文件头那组常量里，modalPan 那一步的 frames
  // 也从它们算 —— 这里只是按帧把它们摆出来。
  const scroll = (() => {
    if (base.modalPanAt === undefined) return 0;
    const d = frame - base.modalPanAt;
    if (d <= 0) return 0;
    if (d >= SCROLL_FRAMES) return PAN_MAX;
    const i = Math.floor(d / STEP_FRAMES);
    const local = d - i * STEP_FRAMES;
    // 停在原地，直到本格的后 STEP_JUMP 帧才开始蹦
    const p = Math.min(1, Math.max(0, (local - STEP_HOLD) / STEP_JUMP));
    const e = 1 - (1 - p) * (1 - p); // EASE.out：起步快、收尾慢
    const to = Math.min(PAN_MAX, (i + 1) * COL_X);
    const from = Math.min(PAN_MAX, i * COL_X);
    return from + (to - from) * e;
  })();

  // ── 镜头：要动导航之前先推过去，操作完再退回来
  const pushIn = interpolate(
    frame,
    [T_DRAG - PUSH_FRAMES - 34, T_DRAG - 34],
    [0, 1],
    {...CLAMP, easing: EASE.inOut},
  );
  const pushOut = interpolate(
    frame,
    [T_BULK + 80, T_BULK + 80 + PUSH_FRAMES],
    [1, 0],
    {...CLAMP, easing: EASE.inOut},
  );
  const focus = Math.min(pushIn, pushOut);

  // ── 镜头 ②：流程走完回开始节点那一段，推近流程行（同 ModeFlowDemo 的写法）
  // camera 是内置步骤、不进 state，所以按步表自己的起止帧算。
  // push 段 0→1，pull 段 1→0，取小 = 这一对的净镜头量。
  const loopFocus = (() => {
    let up = 1;
    let down = 1;
    OPENING_STORY.steps.forEach((s, i) => {
      const c = s as unknown as {type?: string; move?: string; id?: string};
      if (c.type !== 'camera' || c.id !== 'cam-loop') return;
      const from = OPENING_STORY.starts[i];
      const to = from + OPENING_STORY.durs[i];
      if (c.move === 'push') {
        up = interpolate(frame, [from, to], [0, 1], {...CLAMP, easing: EASE.inOut});
      } else {
        down = interpolate(frame, [from, to], [1, 0], {...CLAMP, easing: EASE.inOut});
      }
    });
    return Math.max(0, Math.min(1, Math.min(up, down)));
  })();
  const CAM_ZOOM = 1 + 0.4 * loopFocus;
  const CAM_LIFT = -260 * loopFocus;

  // ── 字幕：一步独立的 caption 步骤，本步起止就是它的起止。
  // 先看画面变完（待选卡片摆出来），字才上；走完才轮到最后一步拉镜头
  const captionOp = interpolate(
    frame,
    [T_CAPTION, T_CAPTION + CAPTION_FADE, CAPTION_END - CAPTION_FADE, CAPTION_END],
    [0, 1, 1, 0],
    CLAMP,
  );

  // ── 视野下移（内容上移）：只在点「排除」前后各挪一点，别整段都在挪。
  // 提前 70 帧到位（要跟着光标落下一起看见），按下后 8 帧开始退，
  // 退完还在 pushOut 之前，不会和收镜头抢
  const pan = interpolate(
    frame,
    [T_BULK_CLICK - 70, T_BULK_CLICK - 70 + PAN_FRAMES, T_BULK_CLICK + 8, T_BULK_CLICK + 8 + PAN_FRAMES],
    [0, 1, 1, 0],
    {...CLAMP, easing: EASE.inOut},
  );

  return (
    <AbsoluteFill
      id={CANVAS_ID}
      style={{
        backgroundColor: COLOR.bg,
        opacity: fadeIn,
        overflow: 'hidden',
        alignItems: 'center',
        justifyContent: 'center'
      }}
    >
      <div
        style={
          {
            width: VIEW_W,
            height: VIEW_H,
            flexShrink: 0,
            // 用 zoom 而不是 transform: scale —— 后者把文字先栅格化再放大，
            // 字边发虚、整体发灰；zoom 走布局管线，按放大后的尺寸重新绘制。
            zoom: ZOOM,
            // 幕间时整块内容淡出。opacity 不建立包含块，不会动到 layout
            opacity: 1 - cardOp,
            // 镜头 ②：推近流程行。锚定在���部（流程行就在底下），
            // 放大时从它往四周散开。和上面那个 zoom 是两层，互不干涉
            transform: `translateY(${Math.round(CAM_LIFT)}px) scale(${CAM_ZOOM.toFixed(3)})`,
            transformOrigin: '50% 88%',
          } as React.CSSProperties
        }
      >
        <ContextCompare
          state={state}
          time={frame}
          // 宽度交给 SCALES 管；这里只管两套尺度之间走到哪、镜头推到哪
          ratio={ratio}
          focus={focus}
          inputOpen={inputOpen}
          panY={PAN_Y * pan}
          canvasW={VIEW_W}
          canvasH={VIEW_H}
          hoverTarget={cursor.hoverTarget}
          pressedTarget={cursor.pressedTarget}
        />
      </div>

      {/* 幕间字卡：一句话，居中，别处全空。
          文字只做整像素位移，不做 scale —— 亚像素重采样会让字一跳一跳 */}
      <div
        style={{
          position: 'absolute',
          inset: 0,
          display: 'flex',
          alignItems: 'center',
          justifyContent: 'center',
          opacity: cardOp,
          pointerEvents: 'none',
        }}
      >
        <div
          style={{
            fontFamily: FONT.family,
            fontSize: SIZE.h2,
            lineHeight: 1.3,
            letterSpacing: 4,
            color: COLOR.text,
            textAlign: 'center',
            transform: `translateY(${Math.round((1 - cardOp) * 10)}px)`,
          }}
        >
          {cardText}
        </div>
      </div>

      {/* 精简档：只留 send / reply —— 原来 93 个 cue 太吵
          （0.9 个/秒，click 占 39 个） */}
      <StorySfx story={OPENING_STORY} defs={OPENING_DEFS} only={SPARSE_SFX} />

      {/* 字幕：一句，贴在画面下方。和幕间字卡不一样 —— 它不清屏，
          画面照常演，字只是说一句。位置 / 字号跟 LuaPack 那套一致 */}
      {captionOp > 0 ? (
        <div
          style={{
            position: 'absolute',
            left: 0,
            right: 0,
            bottom: 56,
            textAlign: 'center',
            whiteSpace: 'pre-line',
            lineHeight: 1.5,
            fontFamily: FONT.family,
            fontSize: 38,
            letterSpacing: 1,
            color: COLOR.textDim,
            opacity: captionOp,
            transform: `translateY(${Math.round((1 - captionOp) * 10)}px)`,
            pointerEvents: 'none',
          }}
        >
          {CAPTION_TEXT}
        </div>
      ) : null}

      {/* 上下文用量条：常驻消息区右上角。数字变了就跳一下 ——
          变化时刻表 USAGE 和画面同源（都是 story.state），不会对不上。
          它挂在 zoom 层外面：字号是屏幕尺度，不跟着内容缩放 */}
      {(() => {
        const u = USAGE.at(frame);
        const {saved} = contextUsage(base, frame);
        return (
          <ContextUsage
            total={u.total}
            prevTotal={u.prev}
            changedAt={u.changedAt}
            time={frame}
            saved={saved}
            opacity={1 - cardOp}
          />
        );
      })()}

      {/* 光标挂在画布根里，坐标才和内容对得上。
          外面这层只加 opacity：opacity 不建立包含块，内部 absolute 的坐标原样不动 */}
      <div
        style={{
          position: 'absolute',
          inset: 0,
          opacity: 1 - cardOp,
          pointerEvents: 'none',
        }}
      >
        <ClickCursor story={OPENING_STORY} />
        <DragCursor story={OPENING_STORY} />
      </div>

      {/* 流程弹窗：点开行首的编辑按钮就盖上来。整屏遮罩，字幕一起让位 */}
      {base.flowModal ? <FlowModal open={modalOpen} scroll={scroll} /> : null}
    </AbsoluteFill>
  );
};
