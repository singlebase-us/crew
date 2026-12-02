// 标签栏的滚轮：标签多到溢出时，竖着滚鼠标（`deltaY`）与触控板横着滑（`deltaX`）都让标签栏左右滚
// （用户 2026-12-02，参照 VS Code 标签栏的 `ScrollableElement` + 隐藏纵向滚动条）。
//
// 监听为什么在这里：AGENTS 规定 keydown / wheel 监听只写在 `keys/`，别处最多是 React 的 `onWheel` 属性；
// 标签栏也要 `preventDefault` 才能不让整页跟着竖滚，所以挂原生 listener、`passive: false`。
// 判断本身在 `tabStripScroll`（纯函数，`bindings.test.ts` 里测）。

import { useEffect, type RefObject } from "react";
import { tabStripScroll } from "./bindings.ts";

function isMac(): boolean {
  return typeof navigator !== "undefined" && /Mac|iPhone|iPad/.test(navigator.platform);
}

/**
 * 给标签条挂滚轮：`ref` 是那个横向滚动的元素，`onScroll` 在滚动后调（标签条用它重算渐隐）。
 * 方向键 / `Alt+←→` 不在这里，那是 `SheetBar` 自己的键盘处理。
 */
export function useTabStripWheel(ref: RefObject<HTMLElement | null>, onScroll: () => void): void {
  useEffect(() => {
    const el = ref.current;
    if (el === null) return;
    const mac = isMac();
    const onWheel = (event: WheelEvent) => {
      // 标签条没溢出时把滚轮让给别人（评审 P3）：否则以后页面能竖滚了，滚过标签条会莫名停住。
      if (el.scrollWidth <= el.clientWidth) return;
      const px = tabStripScroll(event, mac);
      if (px === 0) return;
      event.preventDefault();
      el.scrollLeft += px;
      onScroll();
    };
    el.addEventListener("wheel", onWheel, { passive: false });
    return () => el.removeEventListener("wheel", onWheel);
  }, [ref, onScroll]);
}
