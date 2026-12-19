// 节拍对齐：让指定类型的 step 起点落在 BGM 鼓点网格上（15 帧 = 0.5s @120BPM）。
//
// ── 为什么要有这个 ────────────────────────────────────────────────────
//   鼓点是 120BPM，一拍 15 帧（30fps）。story 里每步的 frames 是「内容驱动」
//   拍脑袋定的（打 12 个字 32 帧、等 40 帧看画面），叠出来的起点基本
//   落在网格外（实测：135 个 cue 里只有 12 个踩中，平均偏 3.7 帧）。
//   于是「鼓点」和「动作」没有关系 —— 用户听不出鼓点在引导什么。
//
// ── 做法 ──────────────────────────────────────────────────────────────
//   不改场景里的 helper（qa() / flowNext() 一次影响多处），而是在
//   story 的 steps 数组上事后微调：让每个「关键 step」的起点 ≡ 0 (mod 15)。
//   Δ 加在它前面那一段里的「最适合承受时间变化」的一步上：
//     card / pause 优先（不产生语义、画面静止），否则挑最长的一步。
//
// ── 为什么不是「每步都对齐」 ──────────────────────────────────────────
//   每步都对齐会把每个动作时长都切碎（40→45、26→30），画面节奏变成「5 帧一挡」。
//   只让关键动作踩点（send / advance），其余步骤的时长保持原样，
//   代价是「关键点之间的总长被凑到 15 的倍数」，total 变化 ~60 帧。
//
// 用法：
//   const story = alignToGrid(makeStory(...), {grid: 15, keyTypes: ['send','advance']});

/** 一段里「最适合承受时间变化」的候选：card/pause 优先，否则最长的一步 */
const pickCarrier = <A extends {type: string}>(
  steps: {i: number; type: string; dur: number}[],
): {i: number; type: string; dur: number} | null => {
  if (!steps.length) return null;
  const quiet = steps.filter((s) => s.type === 'card' || s.type === 'pause');
  if (quiet.length) return quiet.reduce((a, b) => (b.dur > a.dur ? b : a));
  return steps.reduce((a, b) => (b.dur > a.dur ? b : a));
};

/**
 * 让 keyTypes 里那些 step 的起点落在 grid 的倍数上。
 *
 * @param steps   原 steps（不改原数组，返回新数组）
 * @param starts  原 starts（由 makeStory 算出；只需要它来知道每步起点）
 * @param frames  原总帧数
 * @param grid    网格（帧）
 * @param keyTypes 哪些 type 要踩点
 * @param phase   该 story 在主题段里的起始偏移（模 grid）—— 章节起点不一定是 0
 */
export const alignStepsToGrid = <A extends {type: string}>(
  steps: A[],
  starts: number[],
  frames: number,
  grid: number,
  keyTypes: string[],
  phase: number,
): {steps: A[]; totalDelta: number; changed: number} => {
  const key = new Set(keyTypes);
  const durs = starts.map((s, i) => (i + 1 < starts.length ? starts[i + 1] : frames) - s);

  // 需要踩点的 step 下标（按顺序）
  const keyIdx = starts
    .map((at, i) => ({at, i, type: steps[i]?.type ?? ''}))
    .filter((x) => key.has(x.type))
    .map((x) => x.i);

  if (!keyIdx.length) return {steps, totalDelta: 0, changed: 0};

  const out = steps.slice();
  const deltas = new Map<number, number>();
  let cum = 0;
  let prevKeyAt = 0;

  for (const ki of keyIdx) {
    const at = starts[ki];
    const abs = phase + at + cum;
    const r = ((abs % grid) + grid) % grid;
    const need = (grid - r) % grid;
    let delta = need > grid / 2 ? need - grid : need;
    if (delta === 0) {
      prevKeyAt = at;
      continue;
    }

    // Δ 落在 (prevKeyAt, at) 这一段里
    const inner: {i: number; type: string; dur: number}[] = [];
    for (let j = 0; j < steps.length; j++) {
      if (starts[j] >= prevKeyAt && starts[j] < at) {
        inner.push({i: j, type: steps[j].type, dur: durs[j]});
      }
    }
    const c = pickCarrier(inner);
    if (c) {
      deltas.set(c.i, (deltas.get(c.i) ?? 0) + delta);
      cum += delta;
    }
    prevKeyAt = at;
  }

  // 把 deltas 冲进 steps 的 frames（只动 frames 字段，其余不动）
  let changed = 0;
  for (const [i, d] of deltas) {
    const s = out[i] as unknown as {frames?: number};
    s.frames = (s.frames ?? 0) + d;
    changed++;
  }

  return {steps: out, totalDelta: cum, changed};
};
