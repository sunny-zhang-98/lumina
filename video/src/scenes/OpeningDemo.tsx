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
import {FlowModal, PAN_MAX} from '../components/FlowModal';
import {StorySfx} from '../components/StorySfx';
import {CANVAS_ID, ClickCursor, targetBox, useClickCursor} from '../components/ClickCursor';
import {EMPTY_STATE, reduce} from '../components/contextActions';
import type {Action, ContextState} from '../components/contextActions';
import {CLICK_SETTLE} from '../timing';
import {COLOR, EASE, FONT, HEIGHT, SIZE, WIDTH} from '../theme';
import {makeStory, type Step} from '../story';

/** 整轮标记点击的悬停时长：光标的段要比 CLICK_SETTLE 长，按钮别只闪一下 */
const HOVER = 110;

// ---------------------------------------------------------------- 拖动多选
//
// 拖动这一段拆成两半：
//   过程 —— 场景按光标纵坐标逐行点亮（渲染层，见组件里的 swept）
//   抬手 —— dragSelect action 一次性落定（状态层）
// 两边的分界帧必须对齐 ClickCursor 内部的时间表，否则会跳一下。

/** 这一段要选中的五轮 */
const NAV_KEYS = ['t5', 't6', 't7', 't8', 't9'];

/** 按住之后拖多久（帧）。ClickCursor 的 duration = CLICK_SETTLE + 这个数 */
const DRAG_HOLD = 70;
/** 按下开始拖的帧偏移，对齐 ClickCursor 的 pressStart */
const DRAG_PRESS = 40;
/** 抬起的帧偏移，对齐 ClickCursor 的 releaseAt = duration - 18 */
const DRAG_RELEASE = CLICK_SETTLE + DRAG_HOLD - 18;

type Extra = Omit<Step<Action>, 'dur' | 'action'>;

/** 一个动作 + 它的时长。停顿交给 makeStory 统一加 */
const beat = (dur: number, action: Action, extra: Extra = {}): Step<Action> => ({
  dur,
  action,
  ...extra,
});

/** 只有时间的停顿：换字幕、或者让人把刚才那句话看进去 */
const pause = (dur: number): Step<Action> => ({dur});

/** 同帧连做两件事（开渲染视图 + 立刻滚过去），不给停顿 */
const now = (action: Action): Step<Action> => ({dur: 0, hold: 0, action});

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
  extra: {q?: number; a?: number} = {},
): Step<Action>[] => {
  const msgId = `a${no}-0`;
  return [
    beat(
      extra.q ?? 45,
      {type: 'send', id: turnId, no, userId, user},
      {hold: 12},
    ),
    beat(
      extra.a ?? 55,
      {type: 'reply', turnId, id: msgId, block: {kind: 'text', lines}},
      {hold: 12},
    ),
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
  beat(32, {type: 'reply', turnId, id, block: {kind: 'tool', lines: [line]}}, {hold: 8});

/** 这一格跑完，沿链路往前推一格 */
const flowNext = (): Step<Action> => beat(26, {type: 'advance'}, {hold: 4});

export const OPENING_STORY = makeStory<ContextState, Action>(EMPTY_STATE, reduce, [
  // ═══════════════════════════ ① 提需求 → 定方案

  beat(
    40,
    {
      type: 'send',
      id: 't1',
      no: 1,
      userId: 'u1',
      user: '设置页想加一个深色模式开关，现在只能跟着系统走。',
    },
  ),
  // 真实场景几百次调用，这里只演「它在自己干活」，不逐条画
  beat(
    120,
    {type: 'work', turnId: 't1', count: 137, span: 100},
  ),
  beat(
    40,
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
    35,
    {
      type: 'send',
      id: 't2',
      no: 2,
      userId: 'u2',
      user: '存 localStorage，登录的用户要同步到后端。',
    },
  ),
  beat(
    35,
    {type: 'reply', turnId: 't2', id: 'a2-0', block: {kind: 'text', lines: ['那后端得加一个字段，这次一起改？']}},
  ),
  beat(
    30,
    {type: 'send', id: 't3', no: 3, userId: 'u3', user: '先只做前端，后端下个版本再说。'},
  ),
  beat(
    50,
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

  // ═══════════════════════════ ② 上下文清一遍

  pause(30),
  // 进渲染视图：只显示会进上下文的消息。窗口两端都是 0，此刻画面还不该变
  now({type: 'render', on: true}),
  now({type: 'scroll', to: 'u1'}),
  beat(
    120,
    {type: 'markTurn', turnId: 't1', mark: 'summarize'},
    {target: 'u1-summarize', cursorHold: HOVER},
  ),
  now({type: 'scroll', to: 'u2'}),
  beat(
    160,
    {type: 'markTurn', turnId: 't2', mark: 'exclude'},
    {target: 'u2-exclude', cursorHold: HOVER},
  ),
  beat(40, {type: 'send', id: 't4', no: 4, userId: 'u4', user: '按这个方案开始开发吧。'}, {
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
  ], {q: 50}),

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
  ], {q: 50}),

  ...qa('t9', 9, 'u9', '行，我没别的疑问了。', ['那我按这个提交了。'], {
    q: 45,
    a: 45,
  }),

  pause(80),

  // ═══════════════════════════ ④ 这五轮不用留在上下文里

  now({type: 'nav', on: true}),
  // 停够：导航出现后要让观众看清整个界面，再开始推镜头
  pause(80),
  // 按住 nav-t5，往下拖到 nav-t9 —— 五轮一起选中。
  // delay 拉到拖动中段就生效：生效后列表会贴到底，t5~t9 全在视野里，
  // 光标不会拖到面板外面去
  beat(
    120,
    {type: 'dragSelect', keys: NAV_KEYS},
    {
      target: 'nav-t5',
      dragTo: 'nav-t9',
      // 拖的过程由渲染层逐行点亮（见组件里的 swept），
      // 这里只管抬手那一刻把结果落定，所以 delay 贴着 DRAG_RELEASE
      delay: DRAG_RELEASE - 6,
      cursorHold: DRAG_HOLD,
    },
  ),
  beat(50, {type: 'bulk', mark: 'exclude'}, {
    target: 'bulk-exclude',
    cursorHold: HOVER,
  }),
  pause(90),

  // ═══════════════════════════ ⑤ 手动的魅力：连续指令摘要
  //
  // 同一件事问五遍，一次塞过去 vs 分开问。
  // 这一段留给后面讲「流」时用：连续五个指令节点就是这个形状。

  beat(
    70,
    {
      type: 'send',
      id: 't10',
      no: 10,
      userId: 'u10',
      user: ['干完了，帮我总结一下：', ...FIVE.map((x, i) => `${i + 1}. ${x}`)].join('\n'),
    },
  ),
  beat(
    50,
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
    {hold: 20},
  ),
  pause(80),

  // ── 同一件事，分开问
  ...qa('t11', 11, 'u11', '先说第一个：改了哪些文件？', [
    '① useTheme.ts —— 新建，读系统偏好 + localStorage',
    '② Setting.vue —— 加开关，接 useTheme',
    '③ variables.css —— 三处硬编码颜色换成变量',
  ], {q: 40, a: 40}),

  ...qa('t12', 12, 'u12', '第二个：过程中遇到什么问题？', [
    '① 开关切换后刷新退回系统配色 —— useTheme 在 onMounted 才读 localStorage，提到模块顶层解决',
    '② variables.css 变量名和旧代码冲突 —— 加 --lumina- 前缀',
  ], {q: 40, a: 40}),

  ...qa('t13', 13, 'u13', '第三个：关键决策点有哪些？', [
    '① 用 CSS 变量不用 class —— 三处硬编码散在组件里，主题切换不该触发重渲染',
    '② 后端同步留 TODO —— 字段没定，先不动接口',
  ], {q: 40, a: 40}),

  ...qa('t14', 14, 'u14', '第四个：总共写了多少代码？', [
    '新增 186 行，删除 42 行，3 个文件',
    'useTheme.ts 96 行 / Setting.vue 58 行 / variables.css +32 −42',
  ], {q: 40, a: 40}),

  ...qa('t15', 15, 'u15', '最后一个：还有什么没做完？', [
    '① 后端同步没接 —— users.settings 字段下版本加',
    '② 深色下 icon.png 还是深色描边，要出浅色版',
  ], {q: 40, a: 40}),

  // ═══════════════════════════ ⑥ 超长上下文：排除至此 / 简写至此 / 保留
  //
  // DESIGN 第 15–17 行。轮到十几轮、一屏装不下的时候，逐个点太慢 ——
  // 直接在导航里指一个位置，窗口一刀切过去，外面的全部失效。

  pause(70),

  // ── ① 排除至此：指一个位置，它前面的全不进上下文
  now({type: 'select', key: 't12'}),
  beat(45, {type: 'windowFrom', turnId: 't12'}, {
    target: 'win-from',
    cursorHold: HOVER,
  }),
  // 点完把选中放掉，别让高亮赖在导航里
  now({type: 'select', key: null}),
  // 视野交给消息列表：看窗口外的消息一条条消失
  now({type: 'scroll', to: 'u13'}),
  pause(70),
  now({type: 'stick'}),

  // ── ② 简写至此：再指一个位置，中间那段压成一行
  now({type: 'select', key: 't14'}),
  beat(45, {type: 'windowSummarize', turnId: 't14'}, {
    target: 'win-brief',
    cursorHold: HOVER,
  }),
  now({type: 'select', key: null}),
  now({type: 'scroll', to: 'u14'}),
  pause(70),
  now({type: 'stick'}),

  // ── ③ 退出渲染模式：全部消息带着标记回来，这两条要一条条点「保留」
  beat(50, {type: 'render', on: false}, {
    target: 'toggle-only',
    cursorHold: HOVER,
  }),
  // 刚被窗口排除的那两条：翻到它们，一条条捞回来
  now({type: 'scroll', to: 'u11'}),
  pause(50),
  beat(50, {type: 'markTurn', turnId: 't11', mark: 'keep'}, {
    target: 'u11-keep',
    cursorHold: HOVER,
  }),
  beat(50, {type: 'markTurn', turnId: 't12', mark: 'keep'}, {
    target: 'u12-keep',
    cursorHold: HOVER,
  }),

  // ── ④ 切回渲染模式：验一下这两条是不是真的留在了上下文里
  beat(50, {type: 'render', on: true}, {
    target: 'toggle-only',
    cursorHold: HOVER,
  }),
  pause(90),

  // ── 幕间：这一段到此收住，下一段点题。画面整个清空，只留一句话。
  // 不开 action —— 它不属于故事内容，节奏全靠 dur 撑着，别再缩短。
  {dur: 90, interlude: true},

  // ═══════════════════════════ ⑦ 输入区：把流程接住
  //
  // 这一镜到这儿收尾，下一镜是流视图。中间这一步是把手放回键盘：
  // 输入区长出来 → 流程从开始节点起，它是 user_talk，一出场就摆待选 →
  // 点一条 → 流程往下走，流程行换成这条分支的链路，一格一格推

  // 底下本来什么都没有，输入区长出来的那一刻，画面才回到「对话」本身
  beat(40, {type: 'inputBar', on: true}, {hold: 20}),

  // 底下是输入框了，先把消息吸回最新一条，再动流程
  beat(50, {type: 'stick'}, {hold: 20}),

  // 开始节点是 user_talk：它等你。四条去路直接摆出来
  pause(70),

  // 点一条 —— 流程从这儿往下走，待选收起，换成这条分支的链路
  beat(
    46,
    {type: 'pickChoice', id: 's1'},
    {target: 'choice-s1', cursorHold: HOVER},
  ),

  // ── 链路上每一格都和消息对上：send_command 发一轮，tool_call 插一张工具卡。
  //    一格跑完，才往前推一格

  ...qa('t16', 16, 'u16', '改了哪些文件？', [
    '① src/composables/useTheme.ts —— 新建：读系统偏好 + localStorage',
    '② src/views/Setting.vue —— 加开关，接上 useTheme',
    '③ src/styles/variables.css —— 三处硬编码颜色换成变量',
  ], {q: 30, a: 32}),
  flowNext(),

  ...qa('t17', 17, 'u17', '过程中遇到什么问题？', [
    '① 开关切完一刷新就退回系统配色 —— useTheme 的 onMounted 才读 localStorage，挪到模块顶层解决',
    '② variables.css 的新变量名和旧代码撞了 —— 统一加 --lumina- 前缀',
  ], {q: 30, a: 32}),
  flowNext(),

  ...qa('t18', 18, 'u18', '关键决策点有哪些？', [
    '① 用 CSS 变量不用 class —— 三处硬编码散在组件里，主题切换不该触发重渲染',
    '② 后端同步先留 TODO —— 字段没定，接口先不动',
  ], {q: 30, a: 32}),
  flowNext(),

  ...qa('t19', 19, 'u19', '总共写了多少代码？', [
    '新增 186 行，删除 42 行，3 个文件',
    'useTheme.ts 96 行 / Setting.vue 58 行 / variables.css +32 −42',
  ], {q: 30, a: 32}),
  flowNext(),

  ...qa('t20', 20, 'u20', '还有什么没做完？', [
    '① 后端同步没接 —— users.settings 字段下个版本加',
    '② 深色下 icon.png 还是深色描边，要出浅色版',
  ], {q: 30, a: 32}),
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
  ], {q: 30, a: 32}),

  pause(40),

  // ── 最后：点流程行开头的编辑按钮，把整张流图打开
  beat(
    46,
    {type: 'flowModal', on: true},
    {
      target: 'flow-edit',
      cursorHold: HOVER,
    },
  ),
  // 先在最左边停一下，再往右滑：图比弹窗宽，一条线从头到尾
  pause(60),
  beat(180, {type: 'modalPan'}, {hold: 24}),
  pause(90),
]);

/** 片长由 story 自己决定；timeline 里写死一个不小于它的值 */
export const OPENING_DEMO_FRAMES = OPENING_STORY.frames;

// ---------------------------------------------------------------- 镜头时间点

/** 某类动作发生在第几帧。找不到就当无穷远（插值永远到 0） */
const stepAt = (type: Action['type']): number => {
  const i = OPENING_STORY.steps.findIndex((s) => s.action?.type === type);
  return i < 0 ? Number.POSITIVE_INFINITY : OPENING_STORY.starts[i];
};

const T_NAV = stepAt('nav');
const T_DRAG = stepAt('dragSelect');
const T_BULK = stepAt('bulk');
/** 输入区开始长出来的那一帧 */
const T_INPUT = stepAt('inputBar');
/** 输入区长到位要多久 */
const INPUT_FRAMES = 34;
/** 点开流程弹窗的那一帧（有 target，真正生效还要再加 CLICK_SETTLE） */
const T_MODAL = stepAt('flowModal');
/** 弹窗淡入走几帧 */
const MODAL_FRAMES = 14;

/** 推镜头过去 / 收回来，各走多久 */
const PUSH_FRAMES = 36;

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
/** bulk 那一步真正按下按钮的帧：story 的 step 起点 + 光标落定的延时 */
const T_BULK_CLICK = T_BULK + CLICK_SETTLE;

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
  const cursor = useClickCursor(OPENING_STORY.cursor(), REST);
  const base = OPENING_STORY.state(frame);

  // ── 拖动中：鼠标一进到某一行的范围就点亮它，一个一个亮起来。
  // 用行顶边判断，不用中心 —— 用中心得等光标越过中线，手感差半行。
  // 状态机是一次性给结果的（一条 action 五个 key），做不到「跟着手走」；
  // 这里是纯渲染层的临时覆盖，抬手那一刻由 dragSelect action 落定，两边同值。
  const d = frame - T_DRAG;
  const swept =
    d >= DRAG_PRESS && d <= DRAG_RELEASE
      ? NAV_KEYS.filter((k) => {
          const box = targetBox(`nav-${k}`);
          return box !== null && box.top <= cursor.y;
        })
      : undefined;

  const state = swept?.length ? {...base, bulkKeys: swept} : base;

  // ── 幕间字卡：整屏清空，只留一句。画面、字幕、光标一起让位。
  // 字卡不进 zoom 层：它不属于内容，是两次内容之间的黑场，不该被内容尺度带着走。
  const stepIdx = OPENING_STORY.index(frame);
  const curStep = OPENING_STORY.steps[stepIdx];
  const cardLocal = frame - (OPENING_STORY.starts[stepIdx] ?? 0);
  const CARD_FADE = 12;
  const cardDur = curStep?.dur ?? 0;
  const cardOp = curStep?.interlude
    ? Math.min(
        interpolate(cardLocal, [0, CARD_FADE], [0, 1], CLAMP),
        interpolate(cardLocal, [cardDur - CARD_FADE, cardDur], [1, 0], CLAMP),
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

  // ── 流程弹窗：这一下是有 target 的点击，要等鼠标按下那帧才真开，
  // 所以插值的起点也往后挪一个 CLICK_SETTLE，跟 state 对上
  const modalOpen = interpolate(
    frame,
    [T_MODAL + CLICK_SETTLE, T_MODAL + CLICK_SETTLE + MODAL_FRAMES],
    [0, 1],
    CLAMP,
  );

  // ── 弹窗里的横向滑动：起滑帧记在 state 里（modalPan 那个 action），
  // 滑多久在这里定。滑到最右正好是最后一条分支。
  // 别叫 PAN_FRAMES —— 那是上面视野下移用的，同名会把那个盖掉
  const SCROLL_FRAMES = 180;
  const scroll =
    base.modalPanAt === undefined
      ? 0
      : interpolate(
          frame,
          [base.modalPanAt, base.modalPanAt + SCROLL_FRAMES],
          [0, PAN_MAX],
          {...CLAMP, easing: EASE.inOut},
        );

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
          } as React.CSSProperties
        }
      >
        <ContextCompare
          state={state}
          time={frame}
          cursor={cursor}
          // 宽度交给 SCALES 管；这里只管两套尺度之间走到哪、镜头推到哪
          ratio={ratio}
          focus={focus}
          inputOpen={inputOpen}
          panY={PAN_Y * pan}
          canvasW={VIEW_W}
          canvasH={VIEW_H}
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
          {curStep?.note}
        </div>
      </div>

      <StorySfx story={OPENING_STORY} />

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
        <ClickCursor state={cursor} />
      </div>

      {/* 流程弹窗：点开行首的编辑按钮就盖上来。整屏遮罩，字幕一起让位 */}
      {base.flowModal ? <FlowModal open={modalOpen} scroll={scroll} /> : null}
    </AbsoluteFill>
  );
};
