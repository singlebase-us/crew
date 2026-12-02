// 「这一次交互是键盘还是指针，按下时焦点在不在左栏的行上」只在这里记（复审 2-2 / 2-4）。
//
// 用途：换内容之后要不要把 DOM 焦点送进内容。指针 → 送（左栏不留橙圈）；键盘 → 焦点留在左栏
// 跟随焦点的那一行（送进 xterm 的话 `Tab` 会被当 0x09 发给程序，只用键盘的人出不来，WCAG 2.1.2）。
//
// 为什么状态放模块里而不是 hook 的 ref：应用快捷键（`Ctrl+Tab`、`Ctrl+Shift+T`、缩放）在
// `keys/useKeyDispatch.ts` 的 window 捕获阶段就被拦下并 `stopPropagation`，挂在别处的 keydown
// 监听收不到（复审 2-4）。所以「键盘」由 `useKeyDispatch` 的捕获处理记，指针由
// `keys/useInputModality.ts` 记，两边都写这一个状态。
//
// 为什么要记「按下时焦点在不在行上」而不是换内容之后再看：新挂载的终端格会自己抢焦点
// （`term/TermPane.tsx` 的聚焦 effect 比 `App` 的早跑），到时候 `document.activeElement` 已经
// 不是那一行了。按下的那一刻才是用户看到的状态。
//
// 读的时候用 `takeInputIntent()`（读并清掉）：一次更换只认一次，别让很久以前的那次点击影响
// 后来的自动更换（终端退出、地址变化）。

export interface InputIntent {
  /** 这一次是指针按下的（不是键盘）。 */
  readonly pointer: boolean;
  /** 按下的那一刻，焦点在左栏的行上（`#aside .row`）。 */
  readonly inRow: boolean;
}

const NOTHING: InputIntent = { pointer: false, inRow: false };

let intent: InputIntent = NOTHING;

/** 焦点现在在不在左栏的行上；只在事件里、有 DOM 的地方调用。 */
export function focusInRow(): boolean {
  const active = document.activeElement;
  return active instanceof HTMLElement && active.closest("#aside .row") !== null;
}

/** 指针按下（只算主键，见 `useInputModality`）。 */
export function notePointerInput(inRow: boolean): void {
  intent = { pointer: true, inRow };
}

/** 任何 keydown：应用快捷键即使被 `useKeyDispatch` 吞掉也走这里。 */
export function noteKeyInput(inRow: boolean): void {
  intent = { pointer: false, inRow };
}

/** 只读：`App` 里紧接着指针点击打开内容时用它决定要不要补送焦点。 */
export function inputIntentNow(): InputIntent {
  return intent;
}

/** 读并清掉：换内容时取一次。 */
export function takeInputIntent(): InputIntent {
  const taken = intent;
  intent = NOTHING;
  return taken;
}
