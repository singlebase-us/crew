// 录制快捷键的接收者（PLAN §4.39.6）：设置页的录制框登记自己，`keys/` 的捕获阶段监听来读。
//
// 录制框开着、并且焦点在它上面时，除不带修饰键的 Esc / Tab / Enter 外的键都交给它、吞掉、不跑命令（不然
// `Ctrl+=` 会先缩放、`F5` 会先被宿主拦、`Ctrl+K` 会先等第二步）。那三个键照常走给对话框：取消、走焦点、保存。
// 同一时刻只有一个录制框；登记返回的函数用来注销（只注销自己，晚到的注销不会把新登记的冲掉）。

import type { KeyEventLike, Stroke } from "./chord.ts";

export interface Recorder {
  /** 这个事件的目标是不是录制框（录制框有焦点才收键，PLAN §4.39.7）。 */
  owns(target: EventTarget | null): boolean;
  /** 收下一次按键：`candidates` 是 `strokeOf` 的候选（输入法组字中为空），`event` 给只按了修饰键时显示用。 */
  take(candidates: readonly Stroke[], event: KeyEventLike): void;
}

let current: Recorder | null = null;

export function registerRecorder(recorder: Recorder): () => void {
  current = recorder;
  return () => {
    if (current === recorder) current = null;
  };
}

/** 此刻收这个事件的录制框；没有登记、或焦点不在它上面时为 null。 */
export function recorderFor(target: EventTarget | null): Recorder | null {
  return current !== null && current.owns(target) ? current : null;
}
