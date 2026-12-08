// 拖动条（`.sash`：左栏边缘 `AsideHandle.tsx`、分屏 `Divider.tsx`）的焦点约定，两处共用一份。
//
// 外观上「强调色」表示三件事之一：指针在上面、正在拖、键盘焦点在它身上。第三种必须只在键盘操作时出现，
// 否则会残留：Chromium 把「上一次输入是不是键盘」记在焦点可见性上，指针按下时直接 `focus()`，只要之前
// 在终端里敲过字，松手、指针移开之后细线仍然是强调色（用户 2026-12-08 报的现象）。
// 指针按下用 `focusVisible: false` 拿焦点，键盘按方向键时再把焦点补成「可见」——`focusVisible: true`
// 对已经有焦点的元素不生效，要先 blur，实测 Chromium 与 Firefox 都是这样。

/** 指针按下时拿焦点（拖动中方向键也能用），但不让它看起来像键盘焦点。
 * 拖动条已经是键盘焦点时（Tab 过来、或按过方向键），`focusVisible: false` 不生效——Chromium、
 * Firefox、WebKit 都一样；先 blur 再重新拿焦点。 */
export function focusForDrag(element: HTMLElement): void {
  if (element.matches(":focus-visible")) element.blur();
  element.focus({ focusVisible: false });
}

/** 键盘在拖动条上操作之后：把焦点补成「可见」，让键盘用户看得见自己在哪里。 */
export function showKeyboardFocus(element: HTMLElement): void {
  if (element.matches(":focus-visible")) return;
  element.blur();
  element.focus({ focusVisible: true });
}
