// 用代码合成几个短音效 —— 不依赖任何素材文件。
//
// 生成 16bit 单声道 PCM，再包成 data URI 交给 <Audio>。
// 想换成真实素材：把下面导出的 data URI 换成 staticFile('audio/xxx.wav') 即可，
// 别的地方一行都不用改。

const RATE = 44100;

/** 确定性噪声：同一个构建里每次取值都一样，不会闪 */
let seed = 20240611;
const noise = () => {
  seed = (seed * 1103515245 + 12345) & 0x7fffffff;
  return (seed / 0x7fffffff) * 2 - 1;
};

/** Float32 波形 → 16bit PCM 的 WAV data URI */
const toWav = (data: Float32Array): string => {
  const n = data.length;
  const buf = new ArrayBuffer(44 + n * 2);
  const v = new DataView(buf);
  const str = (off: number, s: string) => {
    for (let i = 0; i < s.length; i++) v.setUint8(off + i, s.charCodeAt(i));
  };

  str(0, 'RIFF');
  v.setUint32(4, 36 + n * 2, true);
  str(8, 'WAVE');
  str(12, 'fmt ');
  v.setUint32(16, 16, true);
  v.setUint16(20, 1, true); // PCM
  v.setUint16(22, 1, true); // 单声道
  v.setUint32(24, RATE, true);
  v.setUint32(28, RATE * 2, true);
  v.setUint16(32, 2, true);
  v.setUint16(34, 16, true);
  str(36, 'data');
  v.setUint32(40, n * 2, true);

  for (let i = 0; i < n; i++) {
    const s = Math.max(-1, Math.min(1, data[i]));
    v.setInt16(44 + i * 2, s * 0x7fff, true);
  }

  const bytes = new Uint8Array(buf);
  let bin = '';
  for (let i = 0; i < bytes.length; i++) bin += String.fromCharCode(bytes[i]);
  return `data:audio/wav;base64,${btoa(bin)}`;
};

const make = (dur: number, fn: (t: number) => number): string => {
  const n = Math.floor(RATE * dur);
  const out = new Float32Array(n);
  for (let i = 0; i < n; i++) out[i] = fn(i / RATE);
  return toWav(out);
};

/** 点击：一声脆的 */
export const SFX_CLICK = make(0.14, (t) => {
  const e = Math.exp(-t * 110);
  return noise() * e * 0.42 + Math.sin(2 * Math.PI * 1150 * t) * e * 0.38;
});

/** 光点散开：一串高频衰减 */
export const SFX_SPARK = make(0.5, (t) => {
  const e = Math.exp(-t * 7);
  const s =
    Math.sin(2 * Math.PI * 2380 * t) +
    Math.sin(2 * Math.PI * 3170 * t) * 0.7 +
    Math.sin(2 * Math.PI * 4620 * t) * 0.45;
  return s * e * 0.07;
});

/** 切场：闷一点的一下 */
export const SFX_CUT = make(0.24, (t) => {
  const e = Math.exp(-t * 24);
  return Math.sin(2 * Math.PI * 170 * t) * e * 0.45;
});

// ================================================================ 第二批
//
// 按「动作语义」补的，全片共用一套。命名对齐 story 的 action.type，
// 由 sfxTrack 自动配：一个 action 一种声音，场景里不用手写帧位。
// 想换真实素材：把这些 make(...) 换成 staticFile('audio/xxx.wav') 即可。

/** 悬停落到按钮上：极轻的一声 */
export const SFX_HOVER = make(0.05, (t) => {
  const e = Math.exp(-t * 160);
  return Math.sin(2 * Math.PI * 2200 * t) * e * 0.16;
});

/** 消息发出：短促上行 */
export const SFX_SEND = make(0.12, (t) => {
  const e = Math.exp(-t * 42) * Math.min(1, t / 0.008);
  const f = 520 + 900 * t;
  return Math.sin(2 * Math.PI * f * t) * e * 0.30;
});

/** 消息回流：中性的短音，和 send 区分 */
export const SFX_REPLY = make(0.12, (t) => {
  const e = Math.exp(-t * 46) * Math.min(1, t / 0.008);
  const f = 700 - 260 * t;
  return (Math.sin(2 * Math.PI * f * t) + Math.sin(2 * Math.PI * f * 2 * t) * 0.25) * e * 0.26;
});

/** 工具调用：机械感一声 */
export const SFX_TOOL = make(0.08, (t) => {
  const e = Math.exp(-t * 90);
  return (
    noise() * Math.exp(-t * 300) * 0.30 +
    Math.sin(2 * Math.PI * 880 * t) * e * 0.20
  );
});

/** 标记切换：保留(升) / 排除(降) / 简写(中性)。
 *  一个基础音高上下移动就够，别做成三种完全不同的音，否则听着像三种功能 */
const markTone = (dur: number, f0: number, f1: number) =>
  make(dur, (t) => {
    const e = Math.exp(-t * 40) * Math.min(1, t / 0.006);
    const f = f0 + (f1 - f0) * Math.min(1, t / dur);
    return Math.sin(2 * Math.PI * f * t) * e * 0.28;
  });

/** 保留：升 */
export const SFX_MARK_KEEP = markTone(0.15, 660, 990);
/** 排除：降 */
export const SFX_MARK_EXCLUDE = markTone(0.15, 660, 380);
/** 简写：中性 */
export const SFX_MARK_SUMMARIZE = markTone(0.15, 560, 560);

/** 渲染视图开 / 关：开关感，一升一降 */
export const SFX_TOGGLE_ON = make(0.3, (t) => {
  const e = Math.exp(-t * 16) * Math.min(1, t / 0.01);
  return Math.sin(2 * Math.PI * (300 + 700 * t) * t) * e * 0.26;
});

export const SFX_TOGGLE_OFF = make(0.3, (t) => {
  const e = Math.exp(-t * 16) * Math.min(1, t / 0.01);
  return Math.sin(2 * Math.PI * (800 - 520 * t) * t) * e * 0.26;
});

/** 流程推进一格：节拍音 */
export const SFX_ADVANCE = make(0.1, (t) => {
  const e = Math.exp(-t * 60) * Math.min(1, t / 0.004);
  return Math.sin(2 * Math.PI * 420 * t) * e * 0.24;
});

/** 选分支：比 advance 重一点，有落定感 */
export const SFX_PICK = make(0.2, (t) => {
  const e = Math.exp(-t * 22) * Math.min(1, t / 0.006);
  return (
    Math.sin(2 * Math.PI * 520 * t) * 0.5 + Math.sin(2 * Math.PI * 260 * t) * 0.35
  ) * e * 0.32;
});

/** 面板展开：向上/向侧打开 */
export const SFX_OPEN = make(0.4, (t) => {
  const e = Math.min(1, t / 0.03) * Math.exp(-Math.max(0, t - 0.1) * 12);
  const f = 180 + 420 * Math.min(1, t / 0.25);
  return noise() * e * 0.18 + Math.sin(2 * Math.PI * f * t) * e * 0.16;
});

/** 弹窗开 / 关 */
export const SFX_MODAL_OPEN = make(0.25, (t) => {
  const e = Math.exp(-t * 26) * Math.min(1, t / 0.01);
  return Math.sin(2 * Math.PI * (240 + 260 * t) * t) * e * 0.28;
});

export const SFX_MODAL_CLOSE = make(0.25, (t) => {
  const e = Math.exp(-t * 26) * Math.min(1, t / 0.01);
  return Math.sin(2 * Math.PI * (480 - 220 * t) * t) * e * 0.28;
});

/** 弹窗内滑动：低噪，很弱 */
export const SFX_PAN = make(0.6, (t) => {
  const e = Math.min(1, t / 0.04) * Math.max(0, 1 - t / 0.6);
  return noise() * e * 0.10;
});

/** 场景切换：比 SWOOSH 长一点，每章开头一次 */
export const SFX_SCENE = make(0.6, (t) => {
  const e = Math.min(1, t / 0.08) * Math.exp(-Math.max(0, t - 0.12) / 0.24);
  const f = 120 + 400 * t;
  return noise() * e * 0.28 + Math.sin(2 * Math.PI * f * t) * e * 0.18;
});

/** 结论 / 落点：一声收尾，不是音乐 */
export const SFX_SETTLE = make(0.6, (t) => {
  const e = Math.min(1, t / 0.02) * Math.exp(-t * 5.5);
  return (
    Math.sin(2 * Math.PI * 330 * t) * 0.5 +
    Math.sin(2 * Math.PI * 495 * t) * 0.3 +
    Math.sin(2 * Math.PI * 660 * t) * 0.15
  ) * e * 0.22;
});

/** 弱背景鼓点：一小节 4 拍「大·次·大·次」，60BPM（1拍=1s）。
 *  整片铺底用，音量远低于音效，只做节奏底噪，不抢戏。
 *  和别的音效一样是代码合成，想换素材改这一处即可。 */
export const SFX_BGM_BEAT = make(4.0, (t) => {
  const beat = Math.floor(t / 1); // 0..3
  const lt = t - beat * 1; // 本拍内时间
  const isKick = beat % 2 === 0; // 0、2 拍：大；1、3 拍：次
  if (isKick) {
    // 大：低频正弦，快速下滑，闷
    const e = Math.exp(-lt * 18) * Math.min(1, lt / 0.006);
    const f = 90 - 30 * Math.min(1, lt / 0.15);
    return Math.sin(2 * Math.PI * f * lt) * e * 0.5;
  }
  // 次：噪声短促，像军鼓
  const e = Math.exp(-lt * 34) * Math.min(1, lt / 0.004);
  return noise() * e * 0.3;
});

/** 弱背景贝斯线：和鼓点同一小节（4 秒 / 60BPM），走 A 小调四音，
 *  一拍一个音，正弦 + 一点泛音，起音软、尾巴短 —— 只当旋律底，不抢音效。
 *  旋律：A2 - C3 - E3 - D3（大·次·大·次 四拍对齐）。 */
const BASS_NOTES = [110.0, 130.81, 164.81, 146.83]; // A2 C3 E3 D3
export const SFX_BGM_BASS = make(4.0, (t) => {
  const beat = Math.floor(t / 1); // 0..3
  const lt = t - beat * 1;
  const f = BASS_NOTES[beat] ?? BASS_NOTES[0];
  // 起音 8ms，衰减约 0.25s 尾巴
  const e = Math.min(1, lt / 0.008) * Math.exp(-lt * 4.2);
  const s =
    Math.sin(2 * Math.PI * f * lt) * 0.6 +
    Math.sin(2 * Math.PI * f * 2 * lt) * 0.18 +
    Math.sin(2 * Math.PI * f * 3 * lt) * 0.06;
  return s * e * 0.5;
});

// ================================================================ 声音表//
// 一个名字一个 data URI。story 里写 `sfx: 'send'` 就是这里的 key，
// 音量也在这儿定：全片有配音后再整体压一档即可（改 VOLUME 一处）。

export const SFX = {
  click: SFX_CLICK,
  hover: SFX_HOVER,
  cut: SFX_CUT,
  spark: SFX_SPARK,
  send: SFX_SEND,
  reply: SFX_REPLY,
  tool: SFX_TOOL,
  keep: SFX_MARK_KEEP,
  exclude: SFX_MARK_EXCLUDE,
  summarize: SFX_MARK_SUMMARIZE,
  toggleOn: SFX_TOGGLE_ON,
  toggleOff: SFX_TOGGLE_OFF,
  advance: SFX_ADVANCE,
  pick: SFX_PICK,
  open: SFX_OPEN,
  modalOpen: SFX_MODAL_OPEN,
  modalClose: SFX_MODAL_CLOSE,
  pan: SFX_PAN,
  scene: SFX_SCENE,
  settle: SFX_SETTLE,
} as const;

export type SfxName = keyof typeof SFX;

/** 背景鼓点不放进 SFX 表 —— 它不是 `sfx: 'xxx'` 能点的 cue，
 *  是 Main 里全局铺的底，音量单独给（比所有音效低一大截）。 */
export const BGM_BEAT_VOLUME = 0.16;
/** 背景贝斯线：比鼓点更弱一点，只当旋律底 */
export const BGM_BASS_VOLUME = 0.12;

/** 音量分档：点击类最轻，转场/落点最重。
 *  原先给的是「有配音」的档（0.15~0.35），配上波形本身振幅只有 0.16~0.32，
 *  峰值落到 0.05 上下，等于听不见。没有配音时整体要大一档。
 *  有配音后再回来把下面这些乘 0.6~0.7 即可。 */
export const SFX_VOLUME: Record<SfxName, number> = {
  click: 0.7,
  hover: 0.35,
  cut: 1,
  spark: 0.9,
  send: 0.85,
  reply: 0.85,
  tool: 0.85,
  keep: 0.9,
  exclude: 0.9,
  summarize: 0.9,
  toggleOn: 1,
  toggleOff: 1,
  advance: 1,
  pick: 1,
  open: 1,
  modalOpen: 1,
  modalClose: 1,
  pan: 0.5,
  scene: 1,
  settle: 1,
};
