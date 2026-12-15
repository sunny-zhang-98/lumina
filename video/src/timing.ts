// 统一的节奏参数。
//
// 每个动作做完都要停一下 —— 这段停不是浪费，是留给观众看懂刚才发生了什么。
// 所有场景共用这一个数，别各拍各写：写散了之后整片节奏就会一段快一段慢。

/** 工程帧率 */
export const FPS = 30;

/** 每个动作做完后的统一停顿：1 秒 */
export const HOLD_FRAMES = 30;

/**
 * 鼠标从开始移动到按下要走多少帧。
 * 带点击的动作都延后这么多帧才生效 —— 否则按钮在光标到达前就没了。
 * 与 ClickCursor 的 MOVE_B(42) + 按下(12) 对齐。
 */
export const CLICK_SETTLE = 54;

/**
 * 把「只有时长」的 beat 表累加成带绝对帧的动作流。
 * 每条 beat 之后自动加 HOLD_FRAMES —— 调用方只管写动作时长，不用管停顿。
 */
export function toFlow<T extends {at: number}>(
  beats: (Omit<T, 'at'> & {dur: number})[],
): {flow: T[]; frames: number} {
  let at = 0;
  const flow = beats.map(({dur, ...rest}) => {
    const e = {...rest, at} as unknown as T;
    at += dur + HOLD_FRAMES;
    return e;
  });
  return {flow, frames: at};
}

/**
 * 旧时间轴上的帧 → 加了停顿之后的新帧。
 *
 * 字幕这类手写的绝对帧不用重算：把 at 包一层 retime 就跟着走。
 */
export function retime(beats: {dur: number}[], f: number): number {
  let oldAt = 0;
  let newAt = 0;
  for (const b of beats) {
    if (f < oldAt + b.dur) return newAt + (f - oldAt);
    oldAt += b.dur;
    newAt += b.dur + HOLD_FRAMES;
  }
  return newAt;
}

/**
 * 已经有绝对帧的动作流 → 每条动作之后加停顿。
 *
 * 手写 at 的老剧本不用重排：把整条流和片长丢进来，
 * 返回的 flow 帧已经改好，map 用来同步字幕这类手写帧。
 */
export function retimeFlow<T extends {at: number}>(
  flow: T[],
  end: number,
): {flow: T[]; frames: number; map: (f: number) => number} {
  const durs = flow.map(
    (e, i) => (i + 1 < flow.length ? flow[i + 1].at : end) - e.at,
  );
  const beats = durs.map((dur) => ({dur}));
  const map = (f: number) => retime(beats, f);
  return {
    flow: flow.map((e) => ({...e, at: map(e.at)})),
    frames: map(end),
    map,
  };
}
