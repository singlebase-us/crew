// `@xterm/xterm` 的 `Terminal.open()` 会自己 `document.createElement("style")` 插一份样式表，
// 而首页的 CSP 只放行带 nonce 的 style（DESIGN 第 19 条）。这里在终端页挂载期间给
// `document.createElement` 补上 nonce，卸载时还原：指令集不变，只影响终端页。
//
// 用引用计数而不是布尔量：React 严格模式下 effect 会挂载两次，成对的补丁/还原不能互相踩。

import { styleNonce } from "../editor/nonce";

type CreateElement = typeof document.createElement;

const original: CreateElement = document.createElement;
let depth = 0;

export function patchStyleNonce(): () => void {
  const nonce = styleNonce();
  if (nonce === "") return () => {};
  if (depth === 0) {
    document.createElement = ((tagName: string, options?: ElementCreationOptions) => {
      const element = original.call(document, tagName, options);
      if (element instanceof HTMLStyleElement) element.setAttribute("nonce", nonce);
      return element;
    }) as CreateElement;
  }
  depth += 1;
  let restored = false;
  return () => {
    if (restored) return;
    restored = true;
    depth -= 1;
    if (depth === 0) document.createElement = original;
  };
}
