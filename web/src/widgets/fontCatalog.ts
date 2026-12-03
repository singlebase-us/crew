// 本机字体的目录（设置页的字体选择器）：外壳 `list_fonts` 给族名，这里在页面里量一次哪些是等宽的。
// 只读一次、全页共用。

import { useEffect, useState } from "react";
import { listFonts } from "../api/desktop";

export interface FontInfo {
  name: string;
  /** 等宽（`i` 和 `W` 一样宽）：终端只列这些，比例字体在终端里会把格子排乱。 */
  mono: boolean;
}

let loading: Promise<FontInfo[]> | null = null;
let loaded: FontInfo[] | null = null;

/**
 * 等宽：在画布上量 `iiiiiiiiii` 和 `WWWWWWWWWW`，一样宽就是。字体后面接 `serif` 回退：这个字体在 WebView
 * 里用不了时回退成比例字体，量出来不一样宽，不会被误认成等宽。
 */
function isMono(context: CanvasRenderingContext2D, name: string): boolean {
  context.font = `16px "${name.replace(/["\\]/gu, "\\$&")}", serif`;
  return Math.abs(context.measureText("iiiiiiiiii").width - context.measureText("WWWWWWWWWW").width) < 0.5;
}

/**
 * 这个名字在 WebView 里能不能画出来：分别接 `monospace` 和 `serif` 回退量一段字的宽度，跟只用回退时一样
 * 就是没认出来。用来迁移旧设置里那些族名表上拼法不同的名字（`migrateFontList`）。
 */
export function canRender(name: string): boolean {
  const context = document.createElement("canvas").getContext("2d");
  if (context === null) return false;
  const sample = "mmmmmmmmmmlliWW@#";
  const width = (family: string) => {
    context.font = `16px ${family}`;
    return context.measureText(sample).width;
  };
  const quoted = `"${name.replace(/["\\]/gu, "\\$&")}"`;
  return ["monospace", "serif"].some((generic) => Math.abs(width(`${quoted}, ${generic}`) - width(generic)) > 0.1);
}

/** 读一次字体表（之后直接给缓存）。 */
export function loadFonts(): Promise<FontInfo[]> {
  loading ??= listFonts().then((names) => {
    const context = document.createElement("canvas").getContext("2d");
    loaded = names.map((name) => ({ name, mono: context === null ? false : isMono(context, name) }));
    return loaded;
  });
  return loading;
}

/** 字体表；还没读到时为 `null`。 */
export function useFonts(): FontInfo[] | null {
  const [fonts, setFonts] = useState<FontInfo[] | null>(loaded);
  useEffect(() => {
    let alive = true;
    void loadFonts().then((list) => {
      if (alive) setFonts(list);
    });
    return () => {
      alive = false;
    };
  }, []);
  return fonts;
}
