// 协作图的「全屏」（PLAN §4.16）：优先用浏览器的 Fullscreen API；不可用或被拒绝时退到
// 「视口内铺满」（CSS 把 `#flow` 固定在视口上，盖住顶栏和左栏）。
//
// 桌面外壳里 crew 页面是远程页、没有 Tauri capability，所以只用 Web 标准 API，不碰 Tauri 窗口 API；
// WebView2 支持元素全屏，至少铺满 webview。

import { useCallback, useEffect, useRef, useState, type RefObject } from "react";
import { fullscreenApiUsable, nextModeOnChange, type FullMode } from "./model.ts";

export interface Fullscreen {
  mode: FullMode;
  toggle: () => void;
}

export function useFullscreen(ref: RefObject<HTMLElement | null>): Fullscreen {
  const [mode, setMode] = useState<FullMode>("off");
  const modeRef = useRef(mode);
  modeRef.current = mode;

  useEffect(() => {
    const onChange = () => setMode((m) => nextModeOnChange(m, document.fullscreenElement, ref.current));
    document.addEventListener("fullscreenchange", onChange);
    const el = ref.current;
    return () => {
      document.removeEventListener("fullscreenchange", onChange);
      // 离开协作图（例如在全屏里点节点跳到员工页）时把全屏一起退掉。
      if (el !== null && document.fullscreenElement === el) document.exitFullscreen().catch(() => {});
    };
  }, [ref]);

  // 视口内铺满时浏览器不管 Esc，自己接；对话框等先处理过（defaultPrevented）的不抢。
  useEffect(() => {
    if (mode !== "fallback") return;
    const onKey = (event: KeyboardEvent) => {
      if (event.key === "Escape" && !event.defaultPrevented) setMode("off");
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [mode]);

  const toggle = useCallback(() => {
    const el = ref.current;
    if (el === null) return;
    if (modeRef.current === "api") {
      document.exitFullscreen().catch(() => setMode("off"));
      return;
    }
    if (modeRef.current === "fallback") {
      setMode("off");
      return;
    }
    if (!fullscreenApiUsable(document, el)) {
      setMode("fallback");
      return;
    }
    // 成功时由 fullscreenchange 置为 `api`；被拒绝（权限策略、没有用户手势）就退到视口内铺满。
    el.requestFullscreen().catch(() => setMode("fallback"));
  }, [ref]);

  return { mode, toggle };
}
