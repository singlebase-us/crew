// 不在 React 树里的东西的悬停提示：xterm 画布里的链接、CodeMirror 自己画的 DOM。它们没有可以套
// `Hint` 的元素，所以报一个矩形（视口坐标）上来，由 `Tooltip.tsx` 的 `HintHost` 用同一个气泡画出来
// （用户 2026-12-09：提示只经统一组件，不写原生 `title`）。
//
// 计时和 `TooltipProvider` 同一套：悬停 `HINT_OPEN_DELAY` 才出；已经有一个开着（从一个链接移到
// 下一个）时直接换。纯状态 + 订阅，测试注入计时器（`pointerHint.test.ts`）。

/** 悬停多久才出（ms）：慢一点，免得扫过一排图标时一路冒气泡。PLAN §4.14「悬停提示」写的是同一个数。 */
export const HINT_OPEN_DELAY = 400;
/** 一个提示刚关掉后这么久（ms）内移到下一个触发元素，不再等 `HINT_OPEN_DELAY`，直接出（Radix 的 skipDelay）。 */
export const HINT_SKIP_DELAY = 300;

/** 提示贴着的矩形（视口坐标，`getBoundingClientRect()` 的形状）。 */
export interface HintRect {
  x: number;
  y: number;
  width: number;
  height: number;
}

export interface PointerHint {
  label: string;
  rect: HintRect;
}

export interface HintTimers {
  set(callback: () => void, ms: number): unknown;
  clear(handle: unknown): void;
}

export class PointerHints {
  private current: PointerHint | null = null;
  private pending: unknown = null;
  private readonly listeners = new Set<() => void>();
  private readonly delay: number;
  private readonly timers: HintTimers;

  constructor(delay: number, timers: HintTimers) {
    this.delay = delay;
    this.timers = timers;
  }

  /** 指针停在 `rect` 上：等一会儿出 `label`；已经开着就立刻换成这一个。 */
  show(label: string, rect: HintRect): void {
    this.cancel();
    if (this.current !== null) {
      this.set({ label, rect });
      return;
    }
    this.pending = this.timers.set(() => {
      this.pending = null;
      this.set({ label, rect });
    }, this.delay);
  }

  /** 指针离开 / 点下去 / 内容变了：没出的不再出，出了的收掉。 */
  hide(): void {
    this.cancel();
    this.set(null);
  }

  snapshot = (): PointerHint | null => this.current;

  subscribe = (listener: () => void): (() => void) => {
    this.listeners.add(listener);
    return () => this.listeners.delete(listener);
  };

  private cancel(): void {
    if (this.pending === null) return;
    this.timers.clear(this.pending);
    this.pending = null;
  }

  private set(next: PointerHint | null): void {
    if (next === this.current) return;
    this.current = next;
    for (const listener of this.listeners) listener();
  }
}

/** 指针箭头大约这么高（px）：气泡放在它下面，不被指针挡住。 */
const POINTER_H = 18;

/** 一个点（指针位置）当矩形用：xterm 的链接只给鼠标事件，不给元素。矩形往下包住指针本身。 */
export function pointRect(x: number, y: number): HintRect {
  return { x, y, width: 1, height: POINTER_H };
}

/** 页面里唯一的一份（`HintHost` 画它）；xterm 链接、CodeMirror 的 `data-hint` 都报到这里。 */
export const pointerHints = new PointerHints(HINT_OPEN_DELAY, {
  set: (callback, ms) => setTimeout(callback, ms),
  clear: (handle) => clearTimeout(handle as ReturnType<typeof setTimeout>),
});
