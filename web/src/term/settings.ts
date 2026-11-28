// 终端设置（PLAN §4.23）：字体、光标、配色，照 VS Code 的 `terminal.integrated.*` 取名和范围。
// 纯函数模块：读写 cookie 的原文、校验、热键缩放；`web-test` 直接测，不碰 DOM。
//
// 存在 cookie 里而不是 localStorage：桌面外壳每次 `--port 0` 换端口，localStorage 跟着源走会丢，
// cookie 不分端口（和界面语言 `crew-lang` 同一个道理）。不写服务端、不写 `~/.crew`。

import { isThemeId, type ThemeChoice } from "./themes.ts";

export type CursorStyle = "block" | "line" | "underline";

/** `normal` / `bold` 和 100–900：VS Code 的 `terminal.integrated.fontWeight` 的取值。 */
export const FONT_WEIGHTS = ["normal", "bold", "100", "200", "300", "400", "500", "600", "700", "800", "900"] as const;
export type FontWeight = (typeof FONT_WEIGHTS)[number];

export const CURSOR_STYLES: readonly CursorStyle[] = ["block", "line", "underline"];

export interface TermSettings extends ThemeChoice {
  fontFamily: string;
  /** 设置里的字号；热键缩放不改它，改 `zoom`。 */
  fontSize: number;
  lineHeight: number;
  letterSpacing: number;
  fontWeight: FontWeight;
  fontWeightBold: FontWeight;
  cursorStyle: CursorStyle;
  cursorBlink: boolean;
  /** 热键缩放的增量（字号的磅数）；`Ctrl+0` 归零，回到 `fontSize`。 */
  zoom: number;
}

/** 默认的等宽字体回退链。写实际的字体名：WebGL 渲染器把字形画进画布，读不了 `var(--mono)`。 */
export const DEFAULT_FONT_FAMILY =
  "'Cascadia Code', 'JetBrains Mono', 'SF Mono', Menlo, Consolas, 'DejaVu Sans Mono', monospace";

/** 设置页字体框的建议项（`<datalist>`）；用户可以自由输入别的。 */
export const FONT_SUGGESTIONS: readonly string[] = [
  DEFAULT_FONT_FAMILY,
  "'Cascadia Mono', monospace",
  "'JetBrains Mono', monospace",
  "'Fira Code', monospace",
  "'Source Code Pro', monospace",
  "'Ubuntu Mono', monospace",
  "'Noto Sans Mono CJK SC', monospace",
  "'Sarasa Mono SC', monospace",
  "Menlo, Monaco, monospace",
  "Consolas, monospace",
  "monospace",
];

/** 范围与步长参考 VS Code：字号 6–100、步长 1；行高至少 1。 */
export const FONT_SIZE = { min: 6, max: 100, step: 1 } as const;
export const LINE_HEIGHT = { min: 1, max: 3, step: 0.1 } as const;
export const LETTER_SPACING = { min: -5, max: 20, step: 0.5 } as const;
/** 字体名写进 cookie，限个长度，免得把 cookie 撑爆（单个 cookie 上限约 4 KB）。 */
export const FONT_FAMILY_MAX = 300;

export const DEFAULT_SETTINGS: TermSettings = {
  fontFamily: DEFAULT_FONT_FAMILY,
  fontSize: 13,
  lineHeight: 1,
  letterSpacing: 0,
  fontWeight: "normal",
  fontWeightBold: "bold",
  cursorStyle: "block",
  cursorBlink: false,
  colorTheme: "crew-dark",
  autoDetectColorScheme: true,
  preferredDarkColorTheme: "crew-dark",
  preferredLightColorTheme: "crew-light",
  zoom: 0,
};

export const TERM_COOKIE = "crew-term";

function inRange(value: unknown, range: { min: number; max: number }): value is number {
  return typeof value === "number" && Number.isFinite(value) && value >= range.min && value <= range.max;
}

function isWeight(value: unknown): value is FontWeight {
  return typeof value === "string" && (FONT_WEIGHTS as readonly string[]).includes(value);
}

/** 字体名能不能存：非空、不超长、没有会破坏 cookie 的 `;` 和换行。 */
export function isFontFamily(value: unknown): value is string {
  return typeof value === "string" && value.trim() !== "" && value.length <= FONT_FAMILY_MAX && !/[;\r\n]/.test(value);
}

/**
 * 校验一份设置：每个字段单独看，坏的那项用默认值，好的照用（cookie 被手改、或者旧版本少了字段时，
 * 不至于整份作废）。缩放后的字号也要落在 6–100 里，越界就把增量收回到边上。
 */
export function sanitize(value: unknown): TermSettings {
  const raw = typeof value === "object" && value !== null && !Array.isArray(value) ? (value as Record<string, unknown>) : {};
  const d = DEFAULT_SETTINGS;
  const fontSize = inRange(raw["fontSize"], FONT_SIZE) ? Math.round(raw["fontSize"]) : d.fontSize;
  const zoom = typeof raw["zoom"] === "number" && Number.isInteger(raw["zoom"]) ? raw["zoom"] : d.zoom;
  return {
    fontFamily: isFontFamily(raw["fontFamily"]) ? raw["fontFamily"] : d.fontFamily,
    fontSize,
    lineHeight: inRange(raw["lineHeight"], LINE_HEIGHT) ? raw["lineHeight"] : d.lineHeight,
    letterSpacing: inRange(raw["letterSpacing"], LETTER_SPACING) ? raw["letterSpacing"] : d.letterSpacing,
    fontWeight: isWeight(raw["fontWeight"]) ? raw["fontWeight"] : d.fontWeight,
    fontWeightBold: isWeight(raw["fontWeightBold"]) ? raw["fontWeightBold"] : d.fontWeightBold,
    cursorStyle: CURSOR_STYLES.includes(raw["cursorStyle"] as CursorStyle) ? (raw["cursorStyle"] as CursorStyle) : d.cursorStyle,
    cursorBlink: typeof raw["cursorBlink"] === "boolean" ? raw["cursorBlink"] : d.cursorBlink,
    colorTheme: isThemeId(raw["colorTheme"]) ? raw["colorTheme"] : d.colorTheme,
    autoDetectColorScheme: typeof raw["autoDetectColorScheme"] === "boolean" ? raw["autoDetectColorScheme"] : d.autoDetectColorScheme,
    preferredDarkColorTheme: isThemeId(raw["preferredDarkColorTheme"]) ? raw["preferredDarkColorTheme"] : d.preferredDarkColorTheme,
    preferredLightColorTheme: isThemeId(raw["preferredLightColorTheme"]) ? raw["preferredLightColorTheme"] : d.preferredLightColorTheme,
    zoom: clampZoom(fontSize, zoom),
  };
}

function clampZoom(fontSize: number, zoom: number): number {
  return Math.min(FONT_SIZE.max - fontSize, Math.max(FONT_SIZE.min - fontSize, zoom));
}

/** cookie 里的原文（`readCookie` 取出来的值）→ 设置；没有或坏了就是默认值。 */
export function parseSettings(cookieValue: string | null): TermSettings {
  if (cookieValue === null || cookieValue === "") return { ...DEFAULT_SETTINGS };
  try {
    return sanitize(JSON.parse(decodeURIComponent(cookieValue)));
  } catch {
    return { ...DEFAULT_SETTINGS };
  }
}

/** 设置 → cookie 的值：只存和默认值不同的字段，JSON 再做 URI 编码（cookie 值里不能有 `;` `,` 空格）。 */
export function serializeSettings(settings: TermSettings): string {
  const diff: Record<string, unknown> = {};
  for (const key of Object.keys(DEFAULT_SETTINGS) as (keyof TermSettings)[]) {
    if (settings[key] !== DEFAULT_SETTINGS[key]) diff[key] = settings[key];
  }
  return encodeURIComponent(JSON.stringify(diff));
}

/** 终端实际用的字号：设置的字号 + 缩放增量。 */
export function effectiveFontSize(settings: TermSettings): number {
  return settings.fontSize + settings.zoom;
}

export type ZoomAction = "in" | "out" | "reset";

/** 判断热键要的那几个键盘事件字段（`KeyboardEvent` 天然满足）。 */
export interface KeyLike {
  key: string;
  code: string;
  ctrlKey: boolean;
  metaKey: boolean;
  altKey: boolean;
}

/**
 * 缩放热键：`Ctrl+=` / `Ctrl++` 放大、`Ctrl+-` 缩小、`Ctrl+0` 复位；macOS 上是 Cmd。小键盘的
 * `+` `-` `0` 也算。按 `key` 和 `code` 都认：`Ctrl++` 在美式键盘上是 `Shift+=`，别的布局 `code` 会变。
 */
export function zoomAction(event: KeyLike, mac: boolean): ZoomAction | null {
  const mod = mac ? event.metaKey && !event.ctrlKey : event.ctrlKey && !event.metaKey;
  if (!mod || event.altKey) return null;
  if (event.key === "=" || event.key === "+" || event.code === "Equal" || event.code === "NumpadAdd") return "in";
  if (event.key === "-" || event.key === "_" || event.code === "Minus" || event.code === "NumpadSubtract") return "out";
  if (event.key === "0" || event.code === "Digit0" || event.code === "Numpad0") return "reset";
  return null;
}

/** 按一次缩放之后的设置；到了 6 或 100 就停在那里。 */
export function zoomed(settings: TermSettings, action: ZoomAction): TermSettings {
  const step = action === "in" ? FONT_SIZE.step : action === "out" ? -FONT_SIZE.step : null;
  const zoom = step === null ? 0 : clampZoom(settings.fontSize, settings.zoom + step);
  return zoom === settings.zoom ? settings : { ...settings, zoom };
}

/** 滚轮多少像素算缩放一步：鼠标滚一格约 100 px（Chromium），触控板的小步累积起来再算。 */
export const WHEEL_STEP_PX = 100;
const WHEEL_LINE_PX = 40;

/**
 * `Ctrl+滚轮` 的累积：返回新的累积量和这次要缩放几步（正 = 放大，即向上滚）。
 * `deltaMode` 1 是按行（Firefox 式），折成像素再算；2（按页）当一步。
 */
export function wheelZoom(carry: number, deltaY: number, deltaMode: number): { carry: number; steps: number } {
  if (deltaMode === 2) return { carry: 0, steps: deltaY < 0 ? 1 : deltaY > 0 ? -1 : 0 };
  const total = carry - deltaY * (deltaMode === 1 ? WHEEL_LINE_PX : 1);
  const steps = Math.trunc(total / WHEEL_STEP_PX);
  return { carry: total - steps * WHEEL_STEP_PX, steps };
}

/** 设置里的光标样式 → xterm 的写法（VS Code 叫 `line`，xterm 叫 `bar`）。 */
export function xtermCursorStyle(style: CursorStyle): "block" | "bar" | "underline" {
  return style === "line" ? "bar" : style;
}
