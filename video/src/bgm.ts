// BGM：按章节分主题的铺底声部，全部代码合成。
//
// ── 为什么从 sfx.ts 拆出来 ───────────────────────────────────────────────
//   之前 BGM 是「一条 4 秒鼓点 + 一条 4 秒贝斯」，Main 里两个 <Loop> 全局铺满。
//   13 章一个调，观众 30 秒就听腻、自动忽略。
//   现在：4 个主题（intro / preview / main / outro），每章按主题挂，
//   主题之间 crossfade。换织体比换 tempo 更顺滑 —— 全片 BPM 仍统一 60，
//   循环帧数 = 秒数 * 30，和各章的 story 帧率对齐。
//
// ── 每主题 = 若干声部 ───────────────────────────────────────────────────
//   每个声部是一段「长度完全相同」的 PCM（looping 要齐），
//   Main 里每个声部一个 <Loop durationInFrames={loopFrames}>。
//   主题之间不共享声部 —— 换主题要换织体，不只是换音高。
//
// ── 换素材 ──────────────────────────────────────────────────────────────
//   把某个声部的 toWav(...) 换成 staticFile('audio/xxx.wav') 即可，
//   只要保证长度一致（loopFrames * 30 帧 / 30fps = 秒）。

const RATE = 44100;

/** 确定性噪声（同 sfx.ts，单独一份，互不干扰） */
let seed = 9917731;
const noise = () => {
  seed = (seed * 1103515245 + 12345) & 0x7fffffff;
  return (seed / 0x7fffffff) * 2 - 1;
};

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
  v.setUint16(20, 1, true);
  v.setUint16(22, 1, true);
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

/** 渲染一段长度为 dur 秒的波形 */
const render = (dur: number, fn: (t: number, i: number) => number): Float32Array => {
  const n = Math.round(RATE * dur);
  const out = new Float32Array(n);
  for (let i = 0; i < n; i++) out[i] = fn(i / RATE, i);
  return out;
};

/** RMS 归一：把波形整段的均方根拉到 指定 dBFS —— 这才是听感响度。
 *  先算 RMS → 按目标缩放 → 行不动峰值上限（BGM 很轻，不会削）。
 *  为什么 BGM 也非它不可：各层是有节奏的（鼓=脉冲、pad=长音），
 *  峰值对齐时两者的 RMS 能差 10dB，换主题听着就忽大忽小。 */
const rmsNorm = (buf: Float32Array, dB: number): Float32Array => {
  let sq = 0;
  for (let i = 0; i < buf.length; i++) sq += buf[i] * buf[i];
  const rms = Math.sqrt(sq / buf.length);
  if (rms < 1e-9) return buf;
  const g = Math.pow(10, dB / 20) / rms;
  for (let i = 0; i < buf.length; i++) buf[i] *= g;
  return buf;
};

/** 一段里的「无缝 loop」处理：把末尾 10ms 线性淡出到首部，
 *  避开头尾不连续造成的「咔」。返回新 buffer 长度不变。 */
const seamless = (buf: Float32Array): Float32Array => {
  const fade = Math.round(RATE * 0.01);
  const first = buf[0];
  for (let i = 0; i < fade && i < buf.length; i++) {
    const k = i / fade;
    buf[buf.length - 1 - i] = buf[buf.length - 1 - i] * (1 - k) + first * k;
  }
  return buf;
};

// ================================================================ 声部模板

/** 鼓：**120BPM**（一拍 0.5s，一小节 4 拍 = 2s），带切分和踩镲。
 *  之前 60BPM 太沉，听着像「慢镜头」；激情要先有推进感。
 *  织体：kick 0/2 拍、snare 1/3 拍、hi-hat 每半拍（八分）打点，
 *  第 4 小节加一个小「过门」—— 一小节最后一拍多敲两下军鼓，
 *  这是「卡农式推进」的节奏版：每轮有一处不同。
 *  inten：0.7~1.4，主题之间用心率差异拉开。 */
const drums = (dur: number, dB = -30, inten = 1) =>
  toWav(
    rmsNorm(
      seamless(
        render(dur, (t) => {
          const BEAT = 0.5; // 120BPM
          const beatF = t / BEAT; // 第几拍（小数）
          const beat = Math.floor(beatF);
          const lt = t - beat * BEAT; // 本拍内时间
          const isKick = beat % 2 === 0;
          const eighth = Math.floor(t / (BEAT / 2)); // 八分音符序号
          const lt8 = t - eighth * (BEAT / 2);
          // 踩镲：每半拍一个极短噪声点（最轻）
          const hat = noise() * Math.exp(-lt8 * 120) * 0.14;
          // 大鼓：低频下滑，衰减 0.3s
          if (isKick) {
            const e = Math.exp(-lt * 12) * Math.min(1, lt / 0.004);
            const f = 95 - 35 * Math.min(1, lt / 0.12);
            return (Math.sin(2 * Math.PI * f * lt) * e * 0.75 + hat) * inten;
          }
          // 军鼓：噪声 + 一点主体；每 4 小节最后 2 拍加「过门」
          const e = Math.exp(-lt * 22) * Math.min(1, lt / 0.003);
          const snare = noise() * e * 0.55;
          // 过门：beat 3 的后半拍多敲两下小的
          const bar = beat % 4;
          const fill = bar === 3 && lt > 0.25 ? noise() * Math.exp(-(lt - 0.25) * 40) * 0.35 : 0;
          return (snare + fill + hat) * inten;
        }),
      ),
      dB,
    ),
  );

/** 贝斯：**切分节奏**（不再是一拍一个音）+ 起音带一点咬合。
 *  节奏型：0 / 0.75 / 1.5 拍 —— 「哒 ·· 哒 · 哒」，比均匀一拍一音有推动力。
 *  每个音有短 attack（4ms）与快速衰减，配合鼓的 120BPM。
 *  notes 支持多段变奏（同前）。 */
const bass = (dur: number, notes: number[] | number[][], dB = -30, decay = 3.4) => {
  const segs: number[][] = Array.isArray(notes[0])
    ? (notes as number[][])
    : [notes as number[]];
  const segDur = dur / segs.length;
  return toWav(
    rmsNorm(
      seamless(
        render(dur, (t) => {
          const si = Math.min(segs.length - 1, Math.floor(t / segDur));
          const lt0 = t - si * segDur;
          const notes2 = segs[si];
          // 切分节奏：每 2 拍一组，0 / 0.75 / 1.5 处发音
          const B = 0.5; // 一拍 = 0.5s
          const grp = Math.floor(lt0 / (2 * B)); // 每 2 拍一组
          const local = lt0 - grp * (2 * B);
          const pos = local / B; // 组内第几拍
          let hitAt = -1;
          if (pos < 0.06) hitAt = 0;
          else if (pos >= 0.72 && pos < 0.78) hitAt = 0.75;
          else if (pos >= 1.48 && pos < 1.54) hitAt = 1.5;
          if (hitAt < 0) return 0;
          // 落到下一个音：0→0, 0.75→1, 1.5→2
          const idx = hitAt < 0.5 ? 0 : hitAt < 1.2 ? 1 : 2;
          const f = notes2[grp * 2 % notes2.length];
          const lt = local - hitAt * B;
          const e = Math.min(1, lt / 0.004) * Math.exp(-lt * decay * 2.2);
          const s =
            Math.sin(2 * Math.PI * f * lt) * 0.62 +
            Math.sin(2 * Math.PI * f * 2 * lt) * 0.22 +
            Math.sin(2 * Math.PI * f * 3 * lt) * 0.08;
          return s * e * 0.55;
        }),
      ),
      dB,
    ),
  );
};

/** Pad：长音和声，慢 attack / 长 release，正弦叠 3~5 次泛音。
 *  chords 是每 2 秒一组和弦（每音 = Hz）。loop 长度必须是 2 秒的倍数。
 *  支持多段变奏：chords 可以是 number[][]（单段）或 number[][][]（多段）。 */
const pad = (dur: number, chords: number[][] | number[][][], dB = -34) => {
  const segs: number[][][] = Array.isArray(chords[0][0])
    ? (chords as number[][][])
    : [chords as number[][]];
  const segDur = dur / segs.length;
  return toWav(
    rmsNorm(
      seamless(
        render(dur, (t) => {
          const si = Math.min(segs.length - 1, Math.floor(t / segDur));
          const c = segs[si];
          const local = t - si * segDur;
          const ci = Math.floor(local / 2) % c.length;
          const lt = local - Math.floor(local / 2) * 2; // 0..2 秒
          const a = Math.min(1, lt / 0.35);
          const r = Math.max(0, 1 - Math.max(0, lt - 1.5) / 0.5);
          const env = a * r;
          let s = 0;
          for (const f of c[ci]) {
            s +=
              Math.sin(2 * Math.PI * f * t) * 0.4 +
              Math.sin(2 * Math.PI * f * 2 * t) * 0.12 +
              Math.sin(2 * Math.PI * f * 3 * t) * 0.05;
          }
          return (s / c[ci].length) * env;
        }),
      ),
      dB,
    ),
  );
};

/** Arp：**十六分音符**（每 0.25 秒一个音，之前是八分）—— 密度翻倍是「激情」的主要来源。
 *  同时加一个「每 2 拍重音」的力度包络：不是所有音一样响，
 *  偶数位重、奇数位轻，听起来才有律动不是「蜂鸣」。
 *  支持多段变奏（同前）。 */
const arp = (dur: number, notes: number[] | number[][], dB = -34) => {
  const segs: number[][] = Array.isArray(notes[0])
    ? (notes as number[][])
    : [notes as number[]];
  const segDur = dur / segs.length;
  return toWav(
    rmsNorm(
      seamless(
        render(dur, (t) => {
          const si = Math.min(segs.length - 1, Math.floor(t / segDur));
          const local = t - si * segDur;
          const notes2 = segs[si];
          const STEP = 0.25; // 十六分音符
          const step = Math.floor(local / STEP);
          const lt = local - step * STEP;
          const f = notes2[step % notes2.length];
          // 力度：偶数步重（1.0）、奇数步轻（0.55）
          const accent = step % 2 === 0 ? 1 : 0.55;
          const env = Math.min(1, lt / 0.006) * Math.exp(-lt * 14);
          const s =
            Math.sin(2 * Math.PI * f * lt) * 0.6 +
            Math.sin(2 * Math.PI * f * 2 * lt) * 0.22;
          return s * env * accent;
        }),
      ),
      dB,
    ),
  );
};

// ================================================================ 更多乐器声部
//
// 方向：不写「一条能哼的旋律」，而是把**织体**做厚 —— 更多乐器、更多音色、
// 更多层次。单音旋律会抢注意力，和弦与音色堆叠反而更像「专业的配乐」。
//
// 新增 3 件乐器（都无旋律、只是织体）：
//   bells    铃：稀疏的高频亮点，每 2 拍一下
//   woodblock 木鱼：极短的节奏点缀
//   brass    铜管：每小节头的短和弦喷射，有冲击感
//   加 riser：8 秒一次的上扬扫频 —— 「起势」的经典手法
//
// ⚠️ 已删除 strings（弦乐群）：慢起音 0.5s + 5.6Hz 颤音 + 持续和弦长音，
//    听感是背景里一层「呜呜呜」的闷响 —— 用户要求去掉。

/** 高技术感的铃声（原 bells）：FM 调频 + 非整数 ratio —— 金属味/电子，
 *  而不是风铃。稀疏（每 every 拍一个音），但音色是「合成器 bell」。 */
const bells = (dur: number, notes: number[], dB = -33, every = 2) =>
  toWav(
    rmsNorm(
      seamless(
        render(dur, (t) => {
          const BEAT = 0.5;
          const period = every * BEAT;
          const k = Math.floor(t / period);
          const lt = t - k * period;
          const f = notes[k % notes.length];
          const env = Math.min(1, lt / 0.001) * Math.exp(-lt * 5.5);
          // FM：调制器 ratio 1.414（非整数 → 金属/电子），指数随衰减下降
          const idx = 2.4 * (0.25 + 0.75 * Math.exp(-lt * 6));
          const mod = Math.sin(2 * Math.PI * f * 1.414 * lt) * idx;
          return Math.sin(2 * Math.PI * f * lt + mod) * env;
        }),
      ),
      dB,
    ),
  );

/** 电子 click（原 woodblock）：方波短脉冲，八分节奏点缀。
 *  替代原来的正弦木鱼 —— 现在干、脆、电子感。 */
const woodblock = (dur: number, dB = -31, pattern: number[] = [1, 0, 1, 0]) =>
  toWav(
    rmsNorm(
      seamless(
        render(dur, (t) => {
          const BEAT = 0.5;
          const step = Math.floor(t / (BEAT / 2)); // 八分音符序号
          const lt8 = t - step * (BEAT / 2);
          if (!pattern[step % pattern.length]) return 0;
          // 三个音高缓慢上移 → 不是重复的「哔」，有点推进
          const f = 1600 + 240 * (step % 3);
          const env = Math.min(1, lt8 / 0.001) * Math.exp(-lt8 * 70);
          // 方波 = 电子；+ 一点噪声瞬态（咔）
          const sq = Math.sign(Math.sin(2 * Math.PI * f * lt8));
          return (sq * 0.5 + noise() * 0.22 * Math.exp(-lt8 * 400)) * env;
        }),
      ),
      dB,
    ),
  );

/** 铜管（brass）：每小节头一下的短和弦喷射 —— 「有冲击力」的来源。
 *  方波 + 低通 + 0.3s 衰减；chords 每小节一个和弦（每 4 拍 = 2 秒）。 */
const brass = (dur: number, chords: number[][], dB = -29) =>
  toWav(
    rmsNorm(
      seamless(
        render(dur, (t) => {
          const BAR = 2; // 120BPM 一小节 4 拍 = 2s
          const k = Math.floor(t / BAR);
          const lt = t - k * BAR;
          // 只在每小节头 0.35s 内响（其余时间静音）
          if (lt > 0.35) return 0;
          const c = chords[k % chords.length];
          const env = Math.min(1, lt / 0.02) * Math.exp(-lt * 9);
          let s = 0;
          for (const f of c) {
            // 方波：有「铜管」的明亮泛音
            s += Math.sign(Math.sin(2 * Math.PI * f * lt)) * 0.3;
          }
          return (s / c.length) * env;
        }),
      ),
      dB,
    ),
  );

/** riser：8 秒一次的上扬扫频 —— 每段落末尾「起势」。
 *  噪声经过带通，中心频率从 200Hz 扫到 3kHz，音量慢慢涨到顶然后切掉。 */
const riser = (dur: number, dB = -31) =>
  toWav(
    rmsNorm(
      seamless(
        render(dur, (t) => {
          const span = dur / 2; // 每段 8 秒里来一次
          const lt = t % span;
          const p = lt / span; // 0..1 进度
          const env = Math.pow(p, 2.2); // 越往后越响
          const fc = 200 + 2800 * p;
          // 简易带通：正弦载波 + 噪声调制（比 IIR 更简单，也够「扫」）
          const s = Math.sin(2 * Math.PI * fc * lt) * 0.5 + noise() * 0.5;
          return s * env;
        }),
      ),
      dB,
    ),
  );

/** 极弱 shimmer：高频噪 + 正弦拍频，只给 outro / intro 一点空气感 */
const shimmer = (dur: number, dB = -40) =>
  toWav(
    rmsNorm(
      seamless(
        render(dur, (t) => {
          // 两组接近的频率形成慢拍
          const s =
            Math.sin(2 * Math.PI * 2093 * t) * 0.35 +
            Math.sin(2 * Math.PI * 2113 * t) * 0.35 +
            noise() * 0.15;
          // 4 秒一次的呼吸
          const br = 0.5 + 0.5 * Math.sin(2 * Math.PI * (t / dur));
          return s * 0.5 * br;
        }),
      ),
      dB,
    ),
  );

// ================================================================ 主题表

/** 一个声部：循环帧数由主题统一，volume 是相对音量（乘在波形上方的 RMS 上） */
export type BgmLayer = {
  src: string;
  volume: number;
  /** 该层对「全局强度曲线」的响应方式；不配则强度不作用于该层 */
  intensity?: LayerIntensity;
};

/** 层分级响应：低于 from 保持 base，达到 to 时增益到 gain，之间 smoothstep */
export type LayerIntensity = {
  /** 开始增强的强度阈值 */
  from: number;
  /** 达到此强度时增益到 gain */
  to: number;
  /** 最大增益（相对 layer.volume） */
  gain: number;
  /** 阈值以下的基础增益（默认 1 = 不衰减） */
  base?: number;
};

/** 某层在给定全局强度下的增益系数。smoothstep 过渡，避免线性「突然」。 */
export const layerGain = (layer: BgmLayer, intensity: number): number => {
  const r = layer.intensity;
  if (!r) return 1;
  const base = r.base ?? 1;
  if (intensity <= r.from) return base;
  if (intensity >= r.to) return r.gain;
  const p = (intensity - r.from) / (r.to - r.from);
  const e = p * p * (3 - 2 * p);
  return base + (r.gain - base) * e;
};

export type BgmTheme = {
  /** 该主题循环的一次长度（帧）—— 所有声部的 PCM 时长必须 = loopFrames/FPS */
  loopFrames: number;
  layers: BgmLayer[];
};

/** Am 四和弦骨架：Am / F / C / G（根音 A2 F2 C3 G2 + 三音）
 *  只在 MAIN_PAD_4SEG 里被内联使用（这里保留注释用，不导出） */
// const CH_AM_F_C_G: number[][] = [
//   [110.0, 164.81, 220.0], // A2 E3 A3
//   [87.31, 130.81, 174.61], // F2 C3 F3
//   [130.81, 164.81, 261.63], // C3 E3 C4
//   [98.0, 146.83, 196.0], // G2 D3 G3
// ];

// ── 卡农式 4 段变奏（每段对前一段只做一处小改） ─────────────────────
// 规则：段与段之间只改 1~2 个音（换经过音 / 抬八度 / 换三音），
// 4 段听下来像「同一句话说了 4 遍，每遍尾音不同」——听完一轮不觉得重复，
// 整体又有推进感。改太多就变成 4 首不同的歌，反而乱。

/** preview 贝斯 4 段（C-Am-F-G 的根音，每段 2 拍）
 *  进行：1-6-4-5（C–Am–F–G）——
 *  之前是全片共用的 1-5-6-4（C–G–Am–F，王道进行，太满大街）。
 *  换成 1-6-4-5：从主和弦走到 Am 这小调色彩，再经 F 到 G 属和弦
 *  「悬着」等下一轮 C 落回 —— 有走向，不是原地打转。 */
const PREVIEW_BASS_4SEG: number[][] = [
  [130.81, 130.81], // C3 C3
  [110.0, 110.0], // A2 A2 —— Am
  [87.31, 87.31], // F2 F2
  [98.0, 98.0], // G2 G2
];

/** preview arp 4 段（**十六分**，每段 8 个音 = 2 秒；C 大调三和弦分解）
 *  音 = 对应和弦的根/三/五，落在 C5 附近；每段第 8 个音顶高八度做「亮一下」。 */
const PREVIEW_ARP_4SEG: number[][] = [
  [523.25, 659.25, 783.99, 659.25, 523.25, 659.25, 783.99, 1046.5], // C (C5 E5 G5)
  [440.0, 523.25, 659.25, 523.25, 440.0, 523.25, 659.25, 880.0], // Am (A4 C5 E5)
  [349.23, 440.0, 523.25, 440.0, 349.23, 440.0, 523.25, 698.46], // F (F4 A4 C5)
  [392.0, 493.88, 587.33, 493.88, 392.0, 493.88, 587.33, 783.99], // G (G4 B4 D5)
];

/** main 贝斯 4 段（每段 1 组 C Am F G = 4 拍，共 16 拍 = 16 秒） */
const MAIN_BASS_4SEG: number[][] = [
  [130.81, 110.0, 87.31, 98.0], // C3 A2 F2 G2 —— 骨架
  [130.81, 110.0, 87.31, 98.0], // 第 2 段原样（让第 1→2 段「稳」一下）
  [130.81, 110.0, 87.31, 98.0], // 第 3 段同上（靠 arp 变化推进）
  [130.81, 110.0, 87.31, 130.81], // 第 4 段：末拍 G → C，落回主音收尾
];

/** main pad 4 段（C Am F G，每和弦 2 秒） */
const MAIN_PAD_4SEG: number[][][] = [
  [
    [130.81, 196.0, 261.63], // C (C3 G3 C4)
    [110.0, 164.81, 220.0], // Am (A2 E3 A3)
    [87.31, 130.81, 174.61], // F (F2 C3 F3)
    [98.0, 146.83, 196.0], // G (G2 D3 G3)
  ],
  [
    [130.81, 196.0, 261.63],
    [110.0, 164.81, 220.0],
    [87.31, 130.81, 174.61],
    [98.0, 146.83, 196.0],
  ],
  [
    [130.81, 196.0, 329.63], // 高八度 E3 → C 加亮
    [110.0, 164.81, 261.63], // Am 换 C4
    [87.31, 130.81, 220.0], // F 换 A3
    [98.0, 146.83, 293.66], // G 加 D4
  ],
  [
    [130.81, 196.0, 261.63],
    [110.0, 164.81, 220.0],
    [87.31, 130.81, 174.61],
    [130.81, 196.0, 261.63], // 末拍 G → C 收在 C 上
  ],
];


/** main arp 4 段（十六分，每段 4 组和弦：C Am | F G） */
const MAIN_ARP_4SEG: number[][] = [
  [523.25, 659.25, 783.99, 659.25, 440.0, 523.25, 659.25, 523.25], // C → Am
  [349.23, 440.0, 523.25, 440.0, 392.0, 493.88, 587.33, 493.88], // F → G
  [523.25, 659.25, 783.99, 659.25, 440.0, 523.25, 659.25, 880.0], // C → Am（顶到 A5）
  [349.23, 440.0, 523.25, 698.46, 392.0, 493.88, 587.33, 783.99], // F 顶 F5 → G 顶 G5
];

/** intro pad 2 段变奏（16 秒 = 2 段 × 8 秒，每段 4 个 2 秒和弦）
 *  C 大调长音，不加鼓 —— 安静但明亮（「兴奋」的开场，不是忧伤）
 *  进行同上：C–Am–F–G（1-6-4-5） */
const INTRO_PAD_2SEG: number[][][] = [
  [
    [130.81, 196.0, 261.63, 329.63], // C（带 E4）
    [110.0, 164.81, 220.0, 329.63], // Am
    [87.31, 130.81, 174.61, 261.63], // F
    [98.0, 146.83, 196.0, 293.66], // G
  ],
  [
    [130.81, 196.0, 261.63, 329.63], // C
    [110.0, 164.81, 220.0, 329.63], // Am
    [87.31, 130.81, 174.61, 261.63], // F
    [130.81, 196.0, 261.63, 329.63], // 回到 C
  ],
];

/** 4 个主题 —— 数组顺序无关，Main 按 bgmForChapter 的 name 取
 *
 *  ⚠️ 层间音量一致性的关键：每层的波形都先 rmsNorm 到「同一档 RMS」（下面传的
 *  第三个参数），然后 layer.volume 只负责「谁比谁大声」，不再负责
 *  「这层本来就轻/重」。这样 4 个主题混出来的总响度靠得住 ——
 *  之前用峰值归一，鼓（窄脉冲）和 pad（长音）RMS 差 10dB，换主题听着忽大忽小。
 *
 *  每层的层内 RMS 目标（见各函数默认）：
 *    drums：-30 → volume 0.5
 *    bass ：-30 → volume 0.45
 *    pad  ：-34 → volume 0.4
 *    arp  ：-34 → volume 0.3
 *    shimmer：-40 → volume 0.5（很轻）
 *  volume 只是相对微调，别写 1.0 以上（会盖过 SFX）。 */

export const BGM_THEMES: Record<string, BgmTheme> = {
  // 片头：pad + shimmer + 稀疏铃，无鼓 —— 安静但有厚度
  intro: {
    loopFrames: 16 * 30, // 16s
    layers: [
      {src: pad(16, INTRO_PAD_2SEG, -28), volume: 0.5},
      {src: shimmer(16, -36), volume: 0.35},
      {src: bells(16, [1174.66, 1396.91, 1760.0, 1396.91], -33, 4), volume: 0.45}, // 稀疏亮点（D6/F6/A6，偏高）
    ],
  },
  // 预览 5 连：轻快 + 多织体
  // 鼓 + 贝斯 + arp + bells + woodblock
  preview: {
    loopFrames: 8 * 30, // 8s
    layers: [
      {src: drums(8, -26, 0.85), volume: 0.55, intensity: {from: 0.6, to: 0.85, gain: 1.12, base: 0.88}},
      {src: bass(8, PREVIEW_BASS_4SEG, -28), volume: 0.5, intensity: {from: 0.6, to: 0.85, gain: 1.12, base: 0.88}},
      {src: arp(8, PREVIEW_ARP_4SEG, -29), volume: 0.36, intensity: {from: 0.6, to: 0.85, gain: 1.12, base: 0.88}},
      {src: bells(8, [1174.66, 1396.91, 1760.0, 1396.91], -33, 2), volume: 0.45},
      {src: woodblock(8, -31, [0, 1, 0, 1]), volume: 0.45, intensity: {from: 0.6, to: 0.85, gain: 1.1, base: 0.9}},
    ],
  },
  // 正片：全片最丰满
  // 鼓(inten 1.15) + 贝斯 + pad + arp + brass + bells + woodblock + riser
  // intensity：高潮时 brass/riser 大幅渐入，鼓贝斯加重，pad 略让位
  main: {
    loopFrames: 16 * 30, // 16s
    layers: [
      {src: drums(16, -24, 1.15), volume: 0.55, intensity: {from: 0.6, to: 1.15, gain: 1.3, base: 0.85}},
      {src: bass(16, MAIN_BASS_4SEG, -28), volume: 0.5, intensity: {from: 0.6, to: 1.15, gain: 1.25, base: 0.85}},
      {src: pad(16, MAIN_PAD_4SEG, -32), volume: 0.3, intensity: {from: 0.7, to: 1.2, gain: 0.85, base: 1}},
      {src: arp(16, MAIN_ARP_4SEG, -29), volume: 0.34, intensity: {from: 0.7, to: 1.2, gain: 1.2, base: 0.75}},
      {src: brass(16, MAIN_PAD_4SEG[0], -29), volume: 0.42, intensity: {from: 0.8, to: 1.2, gain: 1.4, base: 0.3}},
      {src: bells(16, [1174.66, 1396.91, 1760.0, 1396.91, 1174.66, 1396.91], -33, 2), volume: 0.45, intensity: {from: 0.7, to: 1.2, gain: 1.15, base: 0.9}},
      {src: woodblock(16, -31, [0, 1, 0, 1]), volume: 0.42, intensity: {from: 0.7, to: 1.2, gain: 1.2, base: 0.8}},
      {src: riser(16, -31), volume: 0.32, intensity: {from: 0.85, to: 1.22, gain: 1.5, base: 0.15}},
    ],
  },
  // 片尾：去掉鼓和 brass，只留长音 + 铃 —— 安静收尾
  outro: {
    loopFrames: 8 * 30, // 8s
    layers: [
      {
        src: bass(
          8,
          [
            [130.81, 130.81, 110.0, 110.0], // C3 C3 A2 A2
            [87.31, 87.31, 98.0, 98.0], // F2 F2 G2 G2
          ],
          -30,
          1.2,
        ),
        volume: 0.4,
      },
      {src: shimmer(8, -38), volume: 0.4},
      {src: bells(8, [1174.66, 1396.91, 1174.66, 880.0], -33, 4), volume: 0.45},
    ],
  },
};

// ================================================================ 全局强度曲线
//
// 为什么需要：4 个主题各是一个固定循环，各层音量恒定 —— main 段 104 秒
// 播的是同一个 16 秒 loop 6.4 遍，没有强弱变化，听着平。
// 强度曲线给全片一条「起承转合」：intro 低 → preview 轻快 → main 缓升
// → CompareDemo 顶到 1.25 峰值 → outro 急收。
//
// 强度怎么起作用（见 layerGain）：不是整体调音量（会忽大忽小），
// 而是按层分级 —— 高潮时 brass/riser 大幅渐入、鼓贝斯加重、
// pad 略让位。配器密度变化才是「高潮」的听感来源。

/** 每个章节起点的强度锚点（0~1.25）。未列出的章节兜底 0.8。
 *  峰值 1.25 落在 CompareDemo（全片最后一个正片章节 = 对比/结论）。 */
export const CHAPTER_INTENSITY: Record<string, number> = {
  OpeningTitle: 0.5,
  PreviewSop: 0.6,
  PreviewPolicy: 0.65,
  PreviewRegistry: 0.68,
  PreviewWrap: 0.7,
  PreviewContext: 0.74,
  OpeningDemo: 0.8,
  ModeFlowDemo: 0.9,
  ToolSdkDemo: 0.98,
  LuaPackDemo: 1.08,
  SopDemo: 1.12,
  CompareDemo: 1.18,
  OutroDemo: 0.55,
};

/** 章节布局（供强度曲线用）：只要 id / from / durationInFrames */
export type ChapterLayout = {id: string; from: number; durationInFrames: number};

/** 全局强度曲线：章节锚点 + CompareDemo 内部峰值。
 *  返回 (frame) => 0~1.25 的强度。段内 smoothstep 过渡。 */
export const buildIntensityAt = (
  layout: ChapterLayout[],
): ((frame: number) => number) => {
  if (!layout.length) return () => 0.8;
  const last = layout[layout.length - 1];
  const total = last.from + last.durationInFrames;
  const anchors: {frame: number; v: number}[] = [];

  for (const ch of layout) {
    anchors.push({frame: ch.from, v: CHAPTER_INTENSITY[ch.id] ?? 0.8});
  }

  // 峰值：CompareDemo 55% 处顶满 1.25，并保持到章末（交给 crossfade 急收）
  const cmp = layout.find((c) => c.id === 'CompareDemo');
  if (cmp) {
    anchors.push({frame: cmp.from + Math.round(cmp.durationInFrames * 0.55), v: 1.25});
    anchors.push({frame: cmp.from + cmp.durationInFrames - 1, v: 1.25});
  }
  anchors.push({frame: total, v: 0.38});
  anchors.sort((a, b) => a.frame - b.frame);

  return (frame: number): number => {
    if (frame <= anchors[0].frame) return anchors[0].v;
    if (frame >= anchors[anchors.length - 1].frame) return anchors[anchors.length - 1].v;
    for (let i = 1; i < anchors.length; i++) {
      if (frame <= anchors[i].frame) {
        const a = anchors[i - 1];
        const b = anchors[i];
        if (b.frame === a.frame) return b.v;
        const p = (frame - a.frame) / (b.frame - a.frame);
        const e = p * p * (3 - 2 * p);
        return a.v + (b.v - a.v) * e;
      }
    }
    return anchors[anchors.length - 1].v;
  };
};

/** chapter id → 主题名 */
const THEME_OF: Record<string, keyof typeof BGM_THEMES> = {
  OpeningTitle: 'intro',
  PreviewSop: 'preview',
  PreviewPolicy: 'preview',
  PreviewRegistry: 'preview',
  PreviewWrap: 'preview',
  PreviewContext: 'preview',
  OpeningDemo: 'main',
  ModeFlowDemo: 'main',
  ToolSdkDemo: 'main',
  LuaPackDemo: 'main',
  SopDemo: 'main',
  CompareDemo: 'main',
  OutroDemo: 'outro',
};

/** 未知章节兜底到 main，避免没声音 */
export const bgmForChapter = (id: string): BgmTheme =>
  BGM_THEMES[THEME_OF[id] ?? 'main'];

// 三个主题的层内 RMS 档（见各函数默认）：
//   drums：-30 → volume 0.45    → eff ≈ -36 + MASTER
//   bass ：-30 → volume 0.40
//   pad  ：-34 → volume 0.35
//   arp  ：-34 → volume 0.30
//   shimmer：-40 → volume 0.4
// BGM_MASTER 抬到 1.0（波形 RMS 已经很低，不会再削）。
// 之前 BGM 合计约 -36dB，比 SFX 中位 -18dB 低 18dB —— 等于没放。
// 现在各层 RMS 抬了 2~4dB，合计 -30 ~ -33dB，比 SFX 中位低 ~14dB：
// 有存在感但不抢 cue。还嫌虚就把层 volume 抬 0.1，或把 BGM_MASTER 调到 1.2。
export const BGM_MASTER = 1.0;

/** 主题交界：段尾淡出（渐弱）帧数（30fps 下 30 帧 = 1s）。
 *  ⚠️ 现在只用于**片尾最后一段**的收尾淡出。
 *  主题段之间的交界不再渐弱 —— 改成硬切 + 留白（见 BGM_GAP）。 */
export const BGM_CROSSFADE = 30;

/** 主题段交界处的**空白帧数**（30fps 下 6 帧 ≈ 0.2s）。
 *  不再「渐弱消失 → 渐弱出现」，而是：上一段在末尾直接停掉，
 *  留 0.2s 的空 → 下一段第 0 帧满音量踩进来（「停一下 + 马上兴奋」）。
 *  空白就是耳朵听到的「停顿」，不需要靠音量斜坡制造。 */
export const BGM_GAP = 6;

/** 段首「踩点起势」窗口（帧）。
 *  不再渐入：BGM 从 0 帧就直接满音量进 —— 上一段的淡出留出「停一下」
 *  的空隙，这一段踩着重拍直接砸进来。1s 内没有任何音量爬升。
 *  但有一个例外：要避免在 0 帧和上一段残留的音量正面撞上（上一段已淡
 *  出到 0，所以不撞）。这里只用于「首帧起音」的极短防爆点处理。 */
export const BGM_ATTACK = 2;
