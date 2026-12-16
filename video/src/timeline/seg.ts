// 段：一串有长度的东西，按顺序累加出每段的起止。
//
// 全片只有这一个累加算法。时间线（步骤表）、光标段表、组件内部段表，
// 都是「一串带 frames 的东西」，都用它算起止 —— 别再各写一遍加法。

export type Seg = {
  name: string;
  frames: number;
};

export type Span = {
  name: string;
  frames: number;
  /** 相对这一串开头的起始帧 */
  from: number;
  /** 相对这一串开头的结束帧 */
  to: number;
  /** 这一段多长 = to - from（和 frames 同值，留个别名给「进度 = (t-from)/dur」用） */
  dur: number;
};

/** 按名字覆盖段长，没给的名字保持原值。给 undefined 就是不改 */
export const overrideSegs = (
  segs: Seg[],
  over: Record<string, number | undefined>,
): Seg[] =>
  segs.map((s) =>
    over[s.name] !== undefined ? {...s, frames: over[s.name] as number} : s,
  );

export const accumulate = (segs: Seg[]) => {
  let t = 0;
  const spans: Span[] = segs.map((s) => {
    const from = t;
    t += s.frames;
    return {name: s.name, frames: s.frames, from, to: t, dur: s.frames};
  });
  return {
    spans,
    /** 总长 */
    total: t,
    /** 按名字取一段，取不到当场报错 —— 名字写错不静默 */
    at: (name: string): Span => {
      const s = spans.find((x) => x.name === name);
      if (!s) throw new Error(`段表里没有这一段: ${name}`);
      return s;
    },
  };
};

export type Spans = ReturnType<typeof accumulate>;
