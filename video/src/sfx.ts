// 音效：全部用代码合成，不依赖任何素材文件。
//
// 生成 16bit 单声道 PCM，再包成 data URI 交给 <Audio>。
// 想换成真实素材：把下面导出的 data URI 换成 staticFile('audio/xxx.wav') 即可，
// 别的地方一行都不用改。
//
// ── 结构 ──────────────────────────────────────────────────────────────
//   ① 基建：toWav / make / env / 一阶滤波 / 混响 / 峰值归一
//   ② 四类材质模板：wood（木/打击）glass（玻璃/空气）mech（机械/电子）air（空气/扫频）
//   ③ 位置：SFX 表（名字 → data URI）、SFX_VOLUME（相对音量）
//
// 为什么分类：原先 20 个 cue 全是 sin*exp + noise*exp，听感同质，分不出
// 「点按钮」和「弹窗」。按材质分组后，同一类共用一套波形配方，只换频率，
// 耳朵立刻能分辨「这是木头」「这是玻璃」。
// BGM 已全部挪到 bgm.ts —— 本文件只管 cue。

const RATE = 44100;

/**
 * 确定性噪声：同一个构建里每次取值都一样，不会闪。
 * 注意：噪声会推进 seed，所以同一个 cue 里若有多处噪声，顺序必须固定。
 */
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

/** 按采样率切出一段，用 fn(t) 填满，返回 Float32Array（未经归一） */
const render = (dur: number, fn: (t: number) => number): Float32Array => {
  const n = Math.round(RATE * dur);
  const out = new Float32Array(n);
  for (let i = 0; i < n; i++) out[i] = fn(i / RATE);
  return out;
};

/** 峰值归一：把波形整体缩放到 指定 dBFS 的峰值（负值，如 -9）。
 *  注意：峰值相同 ≠ 听感同样响。短脉冲类（type/tick）峰高但 RMS 极低，
 *  长音类（settle）RMS 高，两者峰值都 -9dB 听着能差 20dB。
 *  所以真正的响度对齐靠下面的 rmsNorm，peakNorm 只用于「防削波」这一层。
 *  顺带防止合成出头（>1 会被 toWav 硬削波）。 */
const peakNorm = (buf: Float32Array, dB: number): Float32Array => {
  let peak = 0;
  for (let i = 0; i < buf.length; i++) {
    const a = Math.abs(buf[i]);
    if (a > peak) peak = a;
  }
  if (peak < 1e-6) return buf;
  const g = Math.pow(10, dB / 20) / peak;
  for (let i = 0; i < buf.length; i++) buf[i] *= g;
  return buf;
};

/** RMS 归一：把整段的均方根 电压 拉到 指定 dBFS —— 这才是「听感响度」。
 *  做法：算 RMS → 按目标 RMS 缩放 → 若峰值被推到 0dBFS 以上就整体压回去
 *  （保留波形形状，代价是 RMS 稍低于目标 —— 削波比稍轻更糟）。
 *  目标 dBFS 取 -18 ~ -24：25 个 cue 的 RMS 落在这些档，SFX_VOLUME 再细分。 */
const rmsNorm = (buf: Float32Array, dB: number): Float32Array => {
  let sq = 0;
  for (let i = 0; i < buf.length; i++) sq += buf[i] * buf[i];
  const rms = Math.sqrt(sq / buf.length);
  if (rms < 1e-9) return buf;

  const g = Math.pow(10, dB / 20) / rms;
  let peak = 0;
  for (let i = 0; i < buf.length; i++) {
    const v = buf[i] * g;
    const a = v < 0 ? -v : v;
    if (a > peak) peak = a;
  }
  // 允许峰值最高到 -1dBFS（留一点余量），超了就整体往下压
  const maxAllowed = Math.pow(10, -1 / 20);
  const finalG = peak > maxAllowed ? g * (maxAllowed / peak) : g;
  for (let i = 0; i < buf.length; i++) buf[i] *= finalG;
  return buf;
};

/** ADSR 包络：a / d / s / r 都是秒；s 是衰减后到 sustain 的保持值（0..1） */
const adsr =
  (a: number, d: number, s: number, dur: number) =>
  (t: number): number => {
    if (t < a) return t / a;
    if (t < a + d) return 1 - (1 - s) * ((t - a) / d);
    // 剩下的时间线性释放到 0（把 r 折成整段长度，避免再算一个 r）
    const tail = Math.max(1e-6, dur - a - d);
    return s * Math.max(0, 1 - (t - a - d) / tail);
  };

/** 一阶低通 / 高通（IIR）：输入 cutoff 频率（Hz）。
 *  cutoff 可以随 t 变（sweep）。 */
const lowpass = (buf: Float32Array, fc: (t: number) => number, inPlace = true) => {
  const out = inPlace ? buf : new Float32Array(buf);
  let y = 0;
  for (let i = 0; i < out.length; i++) {
    const a = 1 - Math.exp((-2 * Math.PI * fc(i / RATE)) / RATE);
    y += a * (buf[i] - y);
    out[i] = y;
  }
  return out;
};

const highpass = (buf: Float32Array, fc: (t: number) => number, inPlace = true) => {
  const out = inPlace ? buf : new Float32Array(buf);
  let y = 0;
  let prev = 0;
  for (let i = 0; i < out.length; i++) {
    const a = 1 - Math.exp((-2 * Math.PI * fc(i / RATE)) / RATE);
    // 一阶高通：y = a*(y + x - x_prev)
    const x = buf[i];
    y = a * (y + x - prev);
    prev = x;
    out[i] = y;
  }
  return out;
};

/** 三段反馈延迟混响：给声音一点「空间」，弱 cue 不至于被噪声埋，
 *  长尾类（settle）不至于干巴巴。
 *  wet 是混入量（0..1），decay 是反馈系数（0.3 快干、0.7 长尾）。 */
const reverb = (buf: Float32Array, wet: number, decay = 0.5): Float32Array => {
  if (wet <= 0) return buf;
  const dw = [0.00084, 0.0012, 0.00202]; // 37 / 53 / 89 ms
  const out = new Float32Array(buf);
  for (let k = 0; k < dw.length; k++) {
    const D = Math.round(RATE * dw[k]);
    // 反馈延迟：wetBuf[i] = dry[i] + wetBuf[i-D] * decay（就是「拿干声加一份衰减回声」）
    const wetBuf = new Float32Array(buf.length);
    for (let i = 0; i < buf.length; i++) {
      const tap = i >= D ? wetBuf[i - D] : 0;
      wetBuf[i] = buf[i] + tap * decay;
    }
    for (let i = 0; i < out.length; i++) out[i] += wetBuf[i] * (wet / dw.length);
  }
  return out;
};

// ================================================================ 材质模板
//
// 每个模板吃一组参数，吐一个已经归一过的 data URI。
// 同一类 cue 用同一个模板，只换频率 —— 听感立刻分层。
//
// ── 调性：科技 / 兴奋 ────────────────────────────────────────────────
//   之前的 glass 用正弦 + 1/n 谐波，听起来像八音盒；wood 用纯正弦下滑，
//   像敲杯子 —— 都偏「可爱」。现在换成电子音源：
//     · fm()    FM 调频（载波 + 调制器），锐边、咬合感 → 合成器 bell
//     · blip()  方波 + 锯齿，干、脆 → UI / 游戏机音效
//     · mech()  方波 + 锯齿，去混响，机械
//   （原 air() 噪声扫频 = 听感「沙沙」，已删除）

/** FM 合成：载波 f + 调制器 f*ratio，调制指数 index 控制「咬合/亮度」。
 *  index 随时间指数衰减 → 音头亮、音尾干净（合成器的经典做法）。
 *  ratio 取非整数（1.414）→ 音色偏「金属/电子」而非「乐器」。 */
const fm = (
  dur: number,
  f0: number,
  f1: number,
  ratio: number,
  index: number,
  decay: number,
  wet = 0.15,
  dB = -10,
) => {
  const n = render(dur, (t) => {
    const f = f0 + (f1 - f0) * Math.min(1, t / dur);
    const aenv = Math.min(1, t / 0.0015); // 1.5ms 起音 —— 比原 glass 的 3ms 更脆
    const denv = Math.exp(-t * decay);
    // 调制指数随包络衰减：音头最刺，音尾慢慢变纯
    const i = index * (0.3 + 0.7 * denv);
    const mod = Math.sin(2 * Math.PI * f * ratio * t) * i;
    return Math.sin(2 * Math.PI * f * t + mod) * aenv * denv;
  });
  return toWav(rmsNorm(reverb(n, wet, 0.42), dB));
};

/** 电子 blip：方波 + 锯齿 + 噪声瞬态。干、脆、无混响 → 游戏机 / UI。
 *  替代原来的 wood（正弦下滑 + 低通）—— 那个听起来像木鱼。 */
const blip = (dur: number, f0: number, f1: number, noiseAmt = 0.45, dB = -14) => {
  const e = adsr(0.0008, dur * 0.7, 0.0, dur);
  const n = render(dur, (t) => {
    const f = f0 + (f1 - f0) * Math.min(1, t / dur);
    const sq = Math.sign(Math.sin(2 * Math.PI * f * t)) * 0.6;
    const saw = ((f * t) % 1) * 2 - 1; // -1..1 锯齿
    return (sq + saw * 0.25) * 0.55 + noise() * (t < 0.004 ? noiseAmt : 0);
  });
  // 方波/锯齿高频刺耳，压到 3.2kHz —— 比原来的 wood(2.2k) 亮，但不刺
  lowpass(n, () => 3200);
  for (let i = 0; i < n.length; i++) n[i] *= e(i / RATE);
  return toWav(rmsNorm(n, dB));
};

/** 木/打击 → 现在走 blip（保留函数名和签名，cue 定义不用改） */
const wood = (dur: number, f0: number, f1: number, noiseAmt = 0.5, dB = -9) =>
  blip(dur, f0, f1, noiseAmt, dB);

/** 玻璃/空气 → 现在走 FM（保留函数名和签名，cue 定义不用改）。
 *  非整数 ratio + 指数衰减的调制指数 = 亮而有「电子」味。 */
const glass = (
  dur: number,
  f0: number,
  f1: number,
  decay = 8,
  wet = 0.2,
  dB = -10,
) => {
  // 短音 index 大（脆），长音 index 稍小（撑得开）
  const index = dur < 0.1 ? 2.4 : 3.2;
  return fm(dur, f0, f1, 2.414, index, decay * 0.85, wet, dB);
};

/** 机械/电子：方波 + 锯齿 + 短噪 burst，干声 → 干脆、机械。
 *  比原来多加一份锯齿，音色更「科技」，低通也抬到 2.6kHz。 */
const mech = (dur: number, f0: number, f1: number, noiseAmt = 0.3, dB = -9) => {
  const n = render(dur, (t) => {
    const f = f0 + (f1 - f0) * Math.min(1, t / dur);
    const sq = Math.sign(Math.sin(2 * Math.PI * f * t));
    const saw = ((f * t) % 1) * 2 - 1;
    const a = Math.min(1, t / 0.0015);
    const d = Math.exp(-t * (dur < 0.15 ? 60 : 26));
    return (sq * 0.5 + saw * 0.18 + noise() * noiseAmt) * a * d;
  });
  lowpass(n, () => 2600);
  return toWav(rmsNorm(n, dB));
};

// ================================================================ 各 cue
//
// 只保留 5 个真实声音（都用了 rmsNorm，整段 RMS 已对齐）：
//   click   -16   操作 / 选择 / 开关
//   send    -18   消息发出
//   reply   -18   消息回来
//   advance -19   流程推进一格
//   settle  -14   落点 / 结论
// 别的名字都在下面 SFX 表里做别名，指向这 5 个之一。

/** 点击：木质一下，比 hover 重 */
export const SFX_CLICK = wood(0.14, 1150, 700, 0.45, -16);

/** 消息发出：**两下固定音高的方波脉冲**（像敲键盘 / 数据打点）。
 *
 *  ⚠️ 踩过两次坑，记一下：
 *   1) 原来 glass(620→1500) 上滑 —— 「泡泡音」的根。只要音高在滑，
 *      大脑就认成泡泡，音色再电子也没用。
 *   2) 换成 FM/saw 但保留上滑 —— 还是泡泡音，只是「尖锐版的泡泡」。
 *  所以这里**彻底不滑**：频率全程恒定，用「两下、第二下更短更轻」
 *  的节奏来制造「发出」的推进感（像敲键盘的两击）。
 *
 *  f = 1175Hz（D6，落在小调外的一点「电子提示音」位置，不跟 BGM 抢）
 *  干声、无混响、0.6ms 起音 —— 硬、脆、电子。 */
export const SFX_SEND = (() => {
  const dur = 0.13;
  const out = render(dur, () => 0);
  const F = 1175;
  // 两击：[起点秒, 长度秒, 强度]
  const hits: [number, number, number][] = [
    [0, 0.032, 1],
    [0.052, 0.042, 0.72],
  ];
  for (const [at, len, amp] of hits) {
    const n0 = Math.round(at * RATE);
    const n1 = Math.round((at + len) * RATE);
    for (let i = n0; i < n1 && i < out.length; i++) {
      const t = (i - n0) / RATE;
      const a = Math.min(1, t / 0.0006);
      const d = Math.exp(-t * 70);
      // 方波为主 + 一点锯齿；**f 恒定**，不随 t 变
      const sq = Math.sign(Math.sin(2 * Math.PI * F * t)) * 0.55;
      const saw = ((F * t) % 1) * 2 - 1;
      out[i] = (sq + saw * 0.2) * a * d * amp;
    }
  }
  return toWav(rmsNorm(lowpass(out, () => 5200), -18));
})();

/** 消息回流：**单一下、固定音高**的方波脉冲 —— 和 send 同一音色家族，
 *  但一击（不是两击）、音高更低，听起来是「应答」。
 *  同样不滑。 */
export const SFX_REPLY = (() => {
  const dur = 0.11;
  const F = 784; // G5
  const n = render(dur, (t) => {
    const a = Math.min(1, t / 0.0006);
    const d = Math.exp(-t * 52);
    const sq = Math.sign(Math.sin(2 * Math.PI * F * t)) * 0.55;
    const saw = ((F * t) % 1) * 2 - 1;
    return (sq + saw * 0.2) * a * d;
  });
  return toWav(rmsNorm(lowpass(n, () => 5200), -18));
})();

/** 流程推进一格：木质节拍音 */
export const SFX_ADVANCE = wood(0.1, 420, 420, 0.25, -19);

export const SFX_SETTLE = glass(0.6, 330, 330, 5.5, 0.35, -14);

// ================================================================ 声音表
//
// 一个名字一个 data URI。story 里写 `sfx: 'send'` 就是这里的 key，
// 音量也在这儿定：全片有配音后再整体压一档即可（改 SFX_VOLUME 一处）。

// ── 音效收敛：25 个名字 → 5 个声音 ────────────────────────────────────
//
// 之前每个动作都有自己的一声音，观众分不清「这声是什么意思」——
// 音效的职责是**引导**，不是表现力。所以合并成 5 个语义：
//
//   click   点 / 选 / 悬停 / 开关 —— 任何「手在操作」的声响
//   send    消息发出（两击）
//   reply   消息回来（一击）
//   advance 流程推进一格
//   settle  落点 / 结论（收尾）
//
// ⚠️ 原来的 scene（空气扫频，听感「沙沙」）已彻底删除 —— 不再有
// 转场音效，切章 / 镜头推拉都是静默。
// ⚠️ 原来的 chime（幕间字编钟）也已删除 —— 幕间字改成「压低 BGM」
// （ducking，见 cardDuck.ts），不再发声。
//
// 其它名字（hover / spark / tool / keep / toggleOn / …）**保留为别名**，
// 值直接指向这 5 个之一的波形 —— 场景里已有的 `sfx: 'xxx'` 不用改，
// 类型也不会报错。想彻底删掉，把 scenes 里的引用改成 5 个之一即可。
export const SFX = {
  click: SFX_CLICK,
  send: SFX_SEND,
  reply: SFX_REPLY,
  advance: SFX_ADVANCE,
  settle: SFX_SETTLE,

  // ── 以下全部是别名（指向上面 5 个） ──
  hover: SFX_CLICK,
  spark: SFX_SETTLE,
  tool: SFX_CLICK,
  keep: SFX_CLICK,
  exclude: SFX_CLICK,
  summarize: SFX_CLICK,
  toggleOn: SFX_CLICK,
  toggleOff: SFX_CLICK,
  pick: SFX_ADVANCE,
  open: SFX_CLICK,
  modalOpen: SFX_CLICK,
  modalClose: SFX_CLICK,
  pan: SFX_CLICK,
  type: SFX_CLICK,
  error: SFX_SETTLE,
  delete: SFX_CLICK,
  tick: SFX_CLICK,
} as const;

export type SfxName = keyof typeof SFX;

/** 音量分档：click 类最轻，转场/落点最重。
 *  波形现在走 rmsNorm（整段 RMS 已对齐到 -13 ~ -26 dBFS），
 *  所以这里的数字是纯相对增益，按「听感大小」调：
 *    ~0.9-1.0 → 转场、弹窗、落点
 *    ~0.8-0.9 → 点击、消息、标记
 *    ~0.3-0.5 → 悬停、极轻的提示
 *  有配音后再回来把下面这些乘 0.6~0.7 即可。 */
export const SFX_VOLUME: Record<SfxName, number> = {
  // 5 个真声音的档位（整体下调一档：原来 0.85~1，现在 0.6~0.72）
  click: 0.6,
  send: 0.7,
  reply: 0.7,
  advance: 0.66,
  settle: 0.7,

  // 别名 —— 跟它们指向的那 5 个同档，避免同一个声音忽大忽小
  hover: 0.6,
  spark: 0.7,
  tool: 0.6,
  keep: 0.6,
  exclude: 0.6,
  summarize: 0.6,
  toggleOn: 0.6,
  toggleOff: 0.6,
  pick: 0.66,
  open: 0.6,
  modalOpen: 0.6,
  modalClose: 0.6,
  pan: 0.6,
  type: 0.6,
  error: 0.7,
  delete: 0.6,
  tick: 0.6,
};
