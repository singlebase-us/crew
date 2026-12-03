// 终端里的链接（PLAN §4.23）：程序用 OSC 8 包起来的超链接，和普通文本里认出来的 http(s) 地址
// （`@xterm/addon-web-links`）走同一套规则。xterm 不设 `linkHandler` 时点 OSC 8 链接会先弹
// `confirm("Do you want to navigate to …")` 再 `window.open`。这里换成和 VS Code 终端一样：
// 悬停有下划线和手形指针（xterm 自带），按住 Ctrl（macOS 是 Cmd）单击才打开，直接开、不确认。
//
// 打开一律用新窗口请求（`window.open` + noopener）：普通浏览器里是新标签页；桌面外壳拦下这个
// 请求交给系统默认浏览器（`desktop/src/page.rs`）。只开 http / https。纯函数模块，`web-test` 用 node 跑。

/** 能打开的链接：http / https 的绝对地址，返回规范化后的地址；别的协议、相对地址、坏地址返回 `null`。 */
export function openableUrl(text: string): string | null {
  let url: URL;
  try {
    url = new URL(text.trim());
  } catch {
    return null;
  }
  return url.protocol === "http:" || url.protocol === "https:" ? url.href : null;
}

/** 判断单击要用到的修饰键（`MouseEvent` 的子集，测试里直接造）。 */
export interface ClickMods {
  ctrlKey: boolean;
  metaKey: boolean;
  altKey: boolean;
  shiftKey: boolean;
}

/**
 * 这次单击是否打开链接：VS Code 终端的习惯，macOS 按住 Cmd、别的系统按住 Ctrl 单击；
 * 不带修饰的单击留给选中文字。多按了 Alt / Shift 不算（Alt 在 xterm 里是强制选择）。
 */
export function opensLink(event: ClickMods, mac: boolean): boolean {
  if (event.altKey || event.shiftKey) return false;
  return mac ? event.metaKey && !event.ctrlKey : event.ctrlKey && !event.metaKey;
}

/**
 * 单击了一个链接（OSC 8 的地址，或纯文本里认出来的那一段）：要打开的地址，不打开时 `null`。
 * 普通单击留给选文字；只开 http / https。
 */
export function linkToOpen(event: ClickMods, text: string, mac: boolean): string | null {
  return opensLink(event, mac) ? openableUrl(text) : null;
}

/** 悬停提示里的修饰键写法。 */
export function linkModifierLabel(mac: boolean): string {
  return mac ? "Cmd" : "Ctrl";
}
