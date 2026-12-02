// 终端的「有键盘输入」判定（PLAN §4.26「预览标签」）。xterm 的 `onData` 既交来用户按的键，也交来它替
// 终端里的程序回的话：DA（`ESC[?6c`）、光标位置（应答 `ESC[6n` 的 `ESC[<行>;<列>R`）、OSC 10/11 颜色、
// 焦点报告（`ESC[I` / `ESC[O`）、DECRQM 等。看数据分不出来（用户按方向键发的也是 `ESC[` 开头），只能看
// 「这批数据是不是用户动作当场发出的」：用户动作开一个窗口，窗口里的数据算键盘输入，其余是自动应答。
//
// 以前把每一批 `onData` 都算成键盘输入：真实的 agent 一连上就查终端（光标位置、焦点报告），应答立刻让
// 预览标签转常驻（用户 2026-12-02：「我点员工实例的时候，tab没有斜体」）。
//
// 窗口开多久取决于 xterm 什么时候发数据：
// - 按键（keydown / keypress）、粘贴：同一个事件里同步发，当前任务结束就该关。
// - 输入法上屏、输入法开着时打的标点：xterm 在 `setTimeout(0)` 里才发（`CompositionHelper` 的
//   `_finalizeComposition` / `_handleAnyTextareaChanges`），那个定时器排在我们之后注册，所以得等两轮宏任务。
// 大写字母（Shift+字母、CapsLock）在 xterm 6 里是从 `keypress` 发的（`CoreBrowserTerminal._keyDown` 的
// macOS IME HACK 先 return），所以 keypress 也必须开窗，否则「按了大写字母」不算键盘输入。

/** 窗口开到什么时候：当前任务结束（`task`），或两轮宏任务之后（`timers`）。 */
export type GestureSpan = "task" | "timers";

/** 默认关窗时机：事件处理（连同里面同步发出的数据）跑完、当前任务结束时。 */
function endOfTask(close: () => void): void {
  queueMicrotask(close);
}

/** 输入法路径：xterm 的 `setTimeout(0)` 排在我们之后，所以再套一层定时器。 */
function endOfTimers(close: () => void): void {
  setTimeout(() => setTimeout(close, 0), 0);
}

/** 一次 DOM 事件该开哪种窗口；不发数据的（keyup）不开。 */
const SPAN_OF: Readonly<Record<string, GestureSpan | null>> = {
  keydown: "task",
  keypress: "task",
  keyup: null,
  paste: "task",
  input: "timers",
  compositionend: "timers",
};

/** `event` 是 `KeyboardEvent`、`InputEvent` 或 `CompositionEvent`；只看类型与输入法的 229 键码。 */
export function gestureSpan(event: { readonly type: string; readonly keyCode?: number }): GestureSpan | null {
  // 输入法开着时打标点 / 数字走 keyCode 229，数据也是延后发的。
  if (event.type === "keydown" && event.keyCode === 229) return "timers";
  return SPAN_OF[event.type] ?? null;
}

/**
 * 一批 `onData` 算不算用户敲的。用户动作用 `open` 开窗、`onData` 用 `take` 取；没开窗来的数据是 xterm
 * 替终端程序回的话，不算。
 */
export class InputWindow {
  private gestures = 0;
  private windows = 0;
  private readonly defer: Readonly<Record<GestureSpan, (close: () => void) => void>>;

  /** `defer` 只给测试换：默认当前任务结束 / 两轮宏任务之后。 */
  constructor(defer: Partial<Record<GestureSpan, (close: () => void) => void>> = {}) {
    this.defer = { task: endOfTask, timers: endOfTimers, ...defer };
  }

  /**
   * 用户动作（按了键、粘贴、输入法上屏）。修饰键、被拦下的快捷键也可能不发数据，所以窗口到期就关；
   * 早到的窗口到期不会把还没到期的长窗口一起关掉（输入法那次要等两轮宏任务）。
   */
  open(span: GestureSpan = "task"): void {
    this.gestures += 1;
    this.windows += 1;
    this.defer[span](() => {
      this.windows -= 1;
      if (this.windows === 0) this.gestures = 0;
    });
  }

  /** `onData` 来了一批：是用户动作发的就 true（一次动作只认一批），否则是自动应答。 */
  take(): boolean {
    if (this.gestures === 0) return false;
    this.gestures -= 1;
    return true;
  }
}
