// 终端右键菜单的复制与粘贴：走系统的异步剪贴板（`navigator.clipboard`），键盘的 Ctrl+Shift+C / V 不走这里
// （那两条由 xterm 与 hc 的按键协议负责）。
//
// 桌面外壳里 WebView2 / WebKitGTK 不一定放开网页读剪贴板（`desktop/` 没调 `enable_clipboard_access()`），
// 浏览器里也要求安全上下文，所以这两个函数不抛异常，只返回成功与否，由调用方提示。

/** 用到的剪贴板接口：浏览器里就是 `navigator.clipboard`，测试里换成假的。 */
export interface ClipboardAccess {
  writeText(text: string): Promise<void>;
  readText(): Promise<string>;
}

/** 系统的剪贴板；页面不是安全上下文、没有 `navigator.clipboard` 时为 `null`。 */
export function systemClipboard(): ClipboardAccess | null {
  // 类型上 `navigator.clipboard` 一定有，实际只有安全上下文（https、localhost）里才有。
  const clipboard: Clipboard | undefined = navigator.clipboard;
  return clipboard === undefined ? null : clipboard;
}

/** 复制一段文字。没有剪贴板、被拒：返回 `false`（空文字算成功：没有东西要写）。 */
export async function copyText(text: string, clipboard: ClipboardAccess | null): Promise<boolean> {
  if (text === "") return true;
  if (clipboard === null) return false;
  try {
    await clipboard.writeText(text);
    return true;
  } catch {
    return false;
  }
}

/**
 * 读剪贴板交给 `paste`。读不到、被拒：返回 `false`；读到空内容：什么都不做，算成功。
 * 终端那边要的是「用户按了粘贴」，所以空内容不能当成粘贴了一个空串。
 */
export async function pasteText(
  clipboard: ClipboardAccess | null,
  paste: (text: string) => void,
): Promise<boolean> {
  if (clipboard === null) return false;
  let text: string;
  try {
    text = await clipboard.readText();
  } catch {
    return false;
  }
  if (text !== "") paste(text);
  return true;
}
