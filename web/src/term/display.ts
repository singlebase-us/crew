// 终端配色与格子尺寸告诉 hc（PLAN §4.23 第 8a 条、§4.26「C 终端配色告诉 hc」）。纯函数，`TermSessions` 照着用。
//
// 程序查询前景色、背景色、光标色（OSC 10 / 11 / 12）和格子像素（`CSI 16 t`）时由 hc 回答，hc 按 viewer 报来的
// `display` 答；不报就用它的默认值（深色背景），浅色主题下程序会按深色挑颜色。所以握手时带上当前主题的颜色和
// xterm 实际排版的格子尺寸，之后主题、字号 / 字体 / 行高 / 字间距、缩放、`devicePixelRatio` 变了再发一条
// `{"display":{…}}`。值没变不发；有变化时把当前全部已知的键一起发（hc 0.1.21 实测按键合并：没带的键保持之前报的值，
// 发全量不依赖这一点）。转不出 `#rrggbb` 的颜色握手和帧里都不带，hc 对那一项用它自己的默认值。

import { type Size, sizeMessage } from "./size.ts";

/** 报给 hc 的显示参数；转不出来的那一项不带。 */
export interface Display {
  fg?: string;
  bg?: string;
  cursor?: string;
  /** 设备像素的格子尺寸 `[宽, 高]`。 */
  cell?: [number, number];
}

/** 格子尺寸的范围（设备像素，服务端同样校验）。 */
export const MIN_CELL_PX = 1;
export const MAX_CELL_PX = 1000;

const HEX = /^#([0-9a-f]{3}|[0-9a-f]{6}|[0-9a-f]{8})$/iu;
const RGB = /^rgba?\(\s*(\d{1,3})\s*,\s*(\d{1,3})\s*,\s*(\d{1,3})\s*(?:,\s*([\d.]+)\s*)?\)$/iu;

const hex2 = (n: number) => n.toString(16).padStart(2, "0");

/**
 * 主题里的颜色 → `#rrggbb`（小写）。认 `#rgb`、`#rrggbb`、`#rrggbbaa`、`rgb()`、`rgba()`；带透明度（alpha 不是满的）
 * 或者认不出来的返回 `null`——那一项就不报，让 hc 用默认值，不去猜。
 */
export function hexColor(value: string | undefined): string | null {
  if (value === undefined) return null;
  const text = value.trim();
  const hex = HEX.exec(text);
  if (hex !== null) {
    const digits = (hex[1] ?? "").toLowerCase();
    if (digits.length === 3) return `#${[...digits].map((d) => d + d).join("")}`;
    if (digits.length === 8) return digits.endsWith("ff") ? `#${digits.slice(0, 6)}` : null;
    return `#${digits}`;
  }
  const rgb = RGB.exec(text);
  if (rgb === null) return null;
  const parts = [rgb[1], rgb[2], rgb[3]].map((part) => Number(part));
  if (parts.some((part) => part > 255)) return null;
  if (rgb[4] !== undefined && Number(rgb[4]) !== 1) return null;
  return `#${parts.map(hex2).join("")}`;
}

/** CSS 像素 × `devicePixelRatio`，四舍五入成设备像素；量不出来或超出 1–1000 时为 `null`。 */
export function devicePixels(css: number, dpr: number): number | null {
  if (!Number.isFinite(css) || !Number.isFinite(dpr) || css <= 0 || dpr <= 0) return null;
  const px = Math.round(css * dpr);
  return px >= MIN_CELL_PX && px <= MAX_CELL_PX ? px : null;
}

/** 终端此刻的显示参数：主题的三种颜色，加上 xterm 实际排版的格子尺寸（CSS 像素）换成设备像素。 */
export function displayOf(
  colors: { foreground?: string; background?: string; cursor?: string },
  cellCss: { width: number; height: number } | null,
  dpr: number,
): Display {
  const display: Display = {};
  const fg = hexColor(colors.foreground);
  const bg = hexColor(colors.background);
  const cursor = hexColor(colors.cursor);
  if (fg !== null) display.fg = fg;
  if (bg !== null) display.bg = bg;
  if (cursor !== null) display.cursor = cursor;
  if (cellCss !== null) {
    const width = devicePixels(cellCss.width, dpr);
    const height = devicePixels(cellCss.height, dpr);
    if (width !== null && height !== null) display.cell = [width, height];
  }
  return display;
}

export function sameDisplay(a: Display | null, b: Display | null): boolean {
  if (a === null || b === null) return a === b;
  return (
    a.fg === b.fg &&
    a.bg === b.bg &&
    a.cursor === b.cursor &&
    a.cell?.[0] === b.cell?.[0] &&
    a.cell?.[1] === b.cell?.[1]
  );
}

/** 握手 query 里的显示参数（`URLSearchParams` 把 `#` 编成 `%23`，服务端只认这种写法）。 */
export function displayParams(display: Display): [string, string][] {
  const params: [string, string][] = [];
  if (display.fg !== undefined) params.push(["fg", display.fg]);
  if (display.bg !== undefined) params.push(["bg", display.bg]);
  if (display.cursor !== undefined) params.push(["cursor", display.cursor]);
  if (display.cell !== undefined) params.push(["cell", `${display.cell[0]}x${display.cell[1]}`]);
  return params;
}

/** 变了才要发的 display 文本帧；没变、或者一个键都没有（服务端要求至少一个）时为 `null`。 */
export function displayMessage(sent: Display | null, next: Display): string | null {
  if (sameDisplay(sent, next) || Object.keys(next).length === 0) return null;
  return JSON.stringify({ display: next });
}

/**
 * 一次重新排版要发的文本帧，按顺序：先 display、再尺寸（字号变了时，程序被 SIGWINCH 叫醒去问格子大小，问到的已经是
 * 新的，同 herdr-app 的 `fit`）。`sentSize` 为 `null` 或 `again` 时尺寸照发（见 `TermSessions` 的 `reclaim`）。
 */
export function refitFrames(
  sent: { display: Display | null; size: Size | null },
  next: { display: Display; size: Size },
  again = false,
): string[] {
  const frames: string[] = [];
  const display = displayMessage(sent.display, next.display);
  if (display !== null) frames.push(display);
  const sizeChanged = sent.size === null || sent.size.cols !== next.size.cols || sent.size.rows !== next.size.rows;
  if (again || sizeChanged) frames.push(sizeMessage(next.size));
  return frames;
}
