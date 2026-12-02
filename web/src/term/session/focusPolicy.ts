// 谁该拿到键盘焦点（复审 2-2）：终端在 WS 接上时还会按「工作区要它聚焦」再抢一次焦点，那比 React 的
// 任何一次 effect 都晚（实测：`App` 把焦点放回左栏行之后又被 `TermSessions.takeFocus` 送进 xterm）。
// 所以「键盘换内容时焦点留在左栏行上」不能只靠 `App` 把焦点放回行上，终端这边也要让一步。
//
// 判定写成纯函数，`node --test` 能直接测（`term/session/` 不能 import `keys/`，所以这里不读输入方式的
// 记录，只看发送方算好的两个事实）。

/** 终端以外还有人在等键盘：可输入控件（输入框、下拉框、可编辑区域），或左栏行（键盘在左栏行走）。 */
export interface FocusHold {
  readonly typingElsewhere: boolean;
  readonly onSidebarRow: boolean;
}

/** 两处之一成立时终端不抢焦点；都不成立才抢（点实例行、点标签这类指针操作用的也是这条）。 */
export function mayTakeFocus(hold: FocusHold): boolean {
  return !hold.typingElsewhere && !hold.onSidebarRow;
}
