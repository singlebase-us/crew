// 协作图的「铺满页面」（PLAN §4.16）：只用 CSS 把 `#flow` 固定在视口上，盖住顶栏和左栏。
//
// 不走 Fullscreen API（用户 2026-11-26：只要在页面内铺满，不要整块屏幕全屏），所以没有
// `fullscreenchange`，也没有第二种状态：开 / 关而已，Esc 自己接。

import { useCallback, useEffect, useState } from "react";

export interface Fullscreen {
  on: boolean;
  toggle: () => void;
}

export function useFullscreen(): Fullscreen {
  const [on, setOn] = useState(false);

  // 铺满时浏览器不管 Esc，自己接；对话框等先处理过（defaultPrevented）的不抢。
  useEffect(() => {
    if (!on) return;
    const onKey = (event: KeyboardEvent) => {
      if (event.key === "Escape" && !event.defaultPrevented) setOn(false);
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [on]);

  const toggle = useCallback(() => setOn((v) => !v), []);

  return { on, toggle };
}
