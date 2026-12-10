// 把解析好的主题写进页面（ADR 0009 §3.11）：13 个颜色变量用 CSSOM 写到 `<html>` 的 style 上（不受 CSP
// `style-src` 限制，不注入 `<style>`）；主题的 `appearance` 写成 `<html data-theme>`，由 `app.css` 的
// `:root[data-theme]` 声明 `color-scheme`。不用内联 `style.colorScheme`：正式构建（lightningcss）把 `light-dark()`
// 降级成 `var(--lightningcss-light, …)` 这种写法，那两个变量只在 CSS 里声明 `color-scheme` 的规则旁边生成；
// xyflow 的 base.css 也靠 `[data-theme=dark] .react-flow` 跟界面明暗。
//
// 换主题时有 `transition` 的元素会花 120 ms 渐变、其余一下就变，看起来像拖尾：值真的变了时先挂
// `data-theme-switching`（`app.css` 里它下面一律 `transition: none`），隔两帧再摘。只隔一帧不够：rAF 回调跑在
// 那一帧的样式重算之前，属性会在新颜色生效前就被摘掉。

import { type ResolvedTheme, sameTheme } from "./resolve.ts";
import { CSS_TOKENS } from "./tokens.ts";

export const SWITCHING_ATTR = "data-theme-switching";
export const APPEARANCE_ATTR = "data-theme";

/** `<html>` 上用得到的那一点（测试里用替身）。 */
export interface ThemeRoot {
  style: { setProperty(name: string, value: string): void };
  setAttribute(name: string, value: string): void;
  removeAttribute(name: string): void;
}

export type RequestFrame = (callback: () => void) => unknown;

/** 最近一次切换的编号：前一次切换的「两帧后摘属性」赶上后一次切换时不摘，免得后一次的颜色带着过渡变过去。 */
let switching = 0;

/**
 * `previous` 为 `null` 是启动时的第一次（窗口还没显示），直接写；和上次画出来一样就什么都不做。
 * 返回是否写了。
 */
export function applyTheme(
  root: ThemeRoot,
  next: ResolvedTheme,
  previous: ResolvedTheme | null,
  frame: RequestFrame,
): boolean {
  if (previous !== null && sameTheme(previous, next)) return false;
  const animate = previous !== null;
  const id = ++switching;
  if (animate) root.setAttribute(SWITCHING_ATTR, "");
  else root.removeAttribute(SWITCHING_ATTR);
  for (const [token] of CSS_TOKENS) root.style.setProperty(token, next.css[token]);
  root.setAttribute(APPEARANCE_ATTR, next.appearance);
  if (animate) {
    frame(() => {
      frame(() => {
        if (id === switching) root.removeAttribute(SWITCHING_ATTR);
      });
    });
  }
  return true;
}
