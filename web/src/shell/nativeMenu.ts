// 哪些地方保留浏览器自己的右键菜单（用户 2026-11-30）：输入框、编辑器要复制粘贴，
// 应用界面（列表、档案正文、终端）不要「返回 / 刷新 / 另存为」那一套，改成自己的菜单。
// 终端有自己的菜单（`term/TermPane.tsx`），所以 `.xterm` 不在名单里。
//
// 纯函数，`web-test` 直接测；挂在 window 上的那一个监听在 `App.tsx`。

/** 判断用的最小形状：`Element.closest` 在 DOM 里查，测试里用假的实现。 */
export interface MenuTarget {
  closest(selector: string): unknown;
}

/**
 * 保留系统菜单的容器。除了语义标签，还有几处「看起来像 div 的输入区」：
 * CodeMirror 的可编辑区（`.cm-content` 是 contenteditable，已经有了），以及带 `data-native-menu` 的容器。
 * xterm 的屏幕（`.xterm`）不在里面：终端有自己的菜单（`term/menu.ts`），见 `term/TermPane.tsx`。
 */
const NATIVE_SELECTOR = [
  "input",
  "textarea",
  "select",
  "[contenteditable]",
  ".cm-content",
  ".cm-editor",
  "[data-native-menu]",
].join(", ");

/** 这个右键目标要不要保留浏览器的菜单。 */
export function wantsNativeMenu(target: MenuTarget | null): boolean {
  if (target === null) return false;
  return target.closest(NATIVE_SELECTOR) !== null;
}
