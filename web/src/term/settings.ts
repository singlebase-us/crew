// 终端设置：字段与默认值的表在 `prefs/appToml.ts`（app.toml 的键），这里留 xterm 那边的换算、
// 字段表 ↔ `TermSettings` 的翻译，以及旧 `crew-term` cookie 的读取（迁移用，§4.36.7）。
//
// 热键缩放的 `zoom` 是内存里的磅数增量，不进 app.toml、也不进旧 cookie 之外的地方：它存
// localStorage 的 `crew-term-zoom`（§4.36.7 第 1 步把旧的 `crew-term` 里的 zoom 搬过去）。

import {
  CURSOR_STYLES,
  DEFAULT_SCROLLBACK,
  FONT_SIZE_RANGE,
  FONT_WEIGHTS,
  GPU_ACCELERATION,
  LETTER_SPACING_RANGE,
  LEGACY_KEYS,
  LINE_HEIGHT_RANGE,
  isTermFontFamily,
  type CursorStyle,
  type FontWeight,
  type GpuAcceleration,
  type SettingsValues,
} from "../prefs/appToml.ts";
import { DEFAULT_TERM_STACK, fontStack, isFamilyName } from "../widgets/fonts.ts";
import { isThemeId, type ThemeChoice } from "./themes.ts";

export { CURSOR_STYLES, FONT_WEIGHTS, GPU_ACCELERATION, type CursorStyle, type FontWeight, type GpuAcceleration };

/** 设置页的输入框用的范围（`step` 只是控件步长，校验在字段表里）。 */
export const FONT_SIZE = { ...FONT_SIZE_RANGE, step: 1 } as const;
export const LINE_HEIGHT = { ...LINE_HEIGHT_RANGE, step: 0.1 } as const;
export const LETTER_SPACING = { ...LETTER_SPACING_RANGE, step: 0.5 } as const;
export const FONT_FAMILY_MAX = 300;
/** 回滚行数的控件范围：0 行也行，上不封顶（§4.36.11 Q1），`step` 只是控件步长。 */
export const SCROLLBACK = { min: 0, max: Number.MAX_SAFE_INTEGER, step: 100 } as const;

/**
 * 交给 xterm 的上限：xterm 建缓冲时按 `rows + scrollback` 算数组长度，超过 2^32 − 1 就抛
 * `RangeError: Invalid array length`，整页进错误边界，值又已经写进文件，下次启动照样崩。
 * 文件里的值不设上限（用户想写多少写多少），只在交给 xterm 这一刻夹住，留 1000 行余量给 `rows`。
 */
export const XTERM_SCROLLBACK_MAX = 0xffff_ffff - 1000;

export function xtermScrollback(scrollback: number): number {
  return Math.min(Math.max(0, Math.floor(scrollback)), XTERM_SCROLLBACK_MAX);
}

/** §4.36.2 `terminal.font_family` 的规则（`widgets/fonts.ts` 的 `isFamilyName` 更严，那是界面字体）。 */
export const isFontFamily: (value: unknown) => value is string = isTermFontFamily;

export interface TermSettings extends ThemeChoice {
  fontFamily: string;
  fontSize: number;
  lineHeight: number;
  letterSpacing: number;
  fontWeight: FontWeight;
  fontWeightBold: FontWeight;
  cursorStyle: CursorStyle;
  cursorBlink: boolean;
  /** 终端保留多少行（`terminal.scrollback`）；连回 serve 时只要其中前 5000 行（`term/size.ts`）。 */
  scrollback: number;
  /** 用不用 WebGL 渲染（`terminal.gpu_acceleration`，见 `session/glAtlas.ts`）。 */
  gpuAcceleration: GpuAcceleration;
  /** 热键缩放的磅数增量（内存值，存 `crew-term-zoom`）。 */
  zoom: number;
}

export const DEFAULT_SETTINGS: TermSettings = {
  fontFamily: "",
  fontSize: 13,
  lineHeight: 1,
  letterSpacing: 0,
  fontWeight: "normal",
  fontWeightBold: "bold",
  cursorStyle: "block",
  cursorBlink: false,
  scrollback: DEFAULT_SCROLLBACK,
  gpuAcceleration: "auto",
  colorTheme: "crew-dark",
  autoDetectColorScheme: true,
  preferredDarkColorTheme: "crew-dark",
  preferredLightColorTheme: "crew-light",
  zoom: 0,
};

/** 旧版存终端设置的 cookie（现在只读，迁移用）。 */
export const TERM_COOKIE = "crew-term";
/** 热键缩放的增量（旧 `crew-term` 的 `zoom`，与 app.toml 无关）。 */
export const TERM_ZOOM_KEY = LEGACY_KEYS.termZoom;

/** app.toml 的值（`terminal.*`）+ 内存里的缩放 → 终端设置。 */
export function terminalOf(values: SettingsValues, zoom: number): TermSettings {
  return {
    fontFamily: values["terminal.font_family"],
    fontSize: values["terminal.font_size"],
    lineHeight: values["terminal.line_height"],
    letterSpacing: values["terminal.letter_spacing"],
    fontWeight: values["terminal.font_weight"],
    fontWeightBold: values["terminal.font_weight_bold"],
    cursorStyle: values["terminal.cursor_style"],
    cursorBlink: values["terminal.cursor_blink"],
    scrollback: values["terminal.scrollback"],
    gpuAcceleration: values["terminal.gpu_acceleration"],
    autoDetectColorScheme: values["terminal.theme.auto_detect"],
    preferredDarkColorTheme: values["terminal.theme.dark"],
    preferredLightColorTheme: values["terminal.theme.light"],
    colorTheme: values["terminal.theme.fixed"],
    zoom,
  };
}

/** 两次设置之间变了的键（不含 `zoom`：它不进 app.toml）。 */
export function termChanges(before: TermSettings, after: TermSettings): Partial<SettingsValues> {
  const changes: Partial<SettingsValues> = {};
  if (before.fontFamily !== after.fontFamily) changes["terminal.font_family"] = after.fontFamily;
  if (before.fontSize !== after.fontSize) changes["terminal.font_size"] = after.fontSize;
  if (before.lineHeight !== after.lineHeight) changes["terminal.line_height"] = after.lineHeight;
  if (before.letterSpacing !== after.letterSpacing) changes["terminal.letter_spacing"] = after.letterSpacing;
  if (before.fontWeight !== after.fontWeight) changes["terminal.font_weight"] = after.fontWeight;
  if (before.fontWeightBold !== after.fontWeightBold) changes["terminal.font_weight_bold"] = after.fontWeightBold;
  if (before.cursorStyle !== after.cursorStyle) changes["terminal.cursor_style"] = after.cursorStyle;
  if (before.cursorBlink !== after.cursorBlink) changes["terminal.cursor_blink"] = after.cursorBlink;
  if (before.scrollback !== after.scrollback) changes["terminal.scrollback"] = after.scrollback;
  if (before.gpuAcceleration !== after.gpuAcceleration) changes["terminal.gpu_acceleration"] = after.gpuAcceleration;
  if (before.autoDetectColorScheme !== after.autoDetectColorScheme) {
    changes["terminal.theme.auto_detect"] = after.autoDetectColorScheme;
  }
  if (before.preferredDarkColorTheme !== after.preferredDarkColorTheme) {
    changes["terminal.theme.dark"] = after.preferredDarkColorTheme;
  }
  if (before.preferredLightColorTheme !== after.preferredLightColorTheme) {
    changes["terminal.theme.light"] = after.preferredLightColorTheme;
  }
  if (before.colorTheme !== after.colorTheme) changes["terminal.theme.fixed"] = after.colorTheme;
  return changes;
}

function inRange(value: number, range: { min: number; max: number }): boolean {
  return value >= range.min && value <= range.max;
}

function isWeight(value: unknown): value is FontWeight {
  return typeof value === "string" && (FONT_WEIGHTS as readonly string[]).includes(value);
}

/** 旧版整串 font-family（`"'Fira Code', monospace"`）也认：读到字体表后由 `migrateTermFont` 收成一个族名。 */
export function isLegacyFontList(value: string): boolean {
  return value !== "" && !isFamilyName(value);
}

export function termFontStack(settings: Pick<TermSettings, "fontFamily">): string {
  return fontStack(settings.fontFamily, DEFAULT_TERM_STACK);
}

/** 旧 cookie 的内容逐字段校验（读坏了就用默认值）。 */
export function sanitize(value: unknown): TermSettings {
  const v = (typeof value === "object" && value !== null ? value : {}) as Record<string, unknown>;
  const settings = { ...DEFAULT_SETTINGS };
  if (isFontFamily(v.fontFamily)) settings.fontFamily = v.fontFamily;
  // 缩放增量是相对设置页选的字号的：字号本身坏了，增量也就没有意义。
  const sized = typeof v.fontSize === "number" && Number.isFinite(v.fontSize) && inRange(Math.round(v.fontSize), FONT_SIZE);
  if (sized) settings.fontSize = Math.round(v.fontSize as number);
  if (typeof v.lineHeight === "number" && inRange(v.lineHeight, LINE_HEIGHT)) settings.lineHeight = v.lineHeight;
  if (typeof v.letterSpacing === "number" && inRange(v.letterSpacing, LETTER_SPACING)) {
    settings.letterSpacing = v.letterSpacing;
  }
  if (isWeight(v.fontWeight)) settings.fontWeight = v.fontWeight;
  if (isWeight(v.fontWeightBold)) settings.fontWeightBold = v.fontWeightBold;
  if (typeof v.cursorStyle === "string" && (CURSOR_STYLES as readonly string[]).includes(v.cursorStyle)) {
    settings.cursorStyle = v.cursorStyle as CursorStyle;
  }
  if (typeof v.cursorBlink === "boolean") settings.cursorBlink = v.cursorBlink;
  if (typeof v.scrollback === "number" && Number.isInteger(v.scrollback) && v.scrollback >= 0) {
    settings.scrollback = v.scrollback;
  }
  if (isThemeId(v.colorTheme)) settings.colorTheme = v.colorTheme;
  if (typeof v.autoDetectColorScheme === "boolean") settings.autoDetectColorScheme = v.autoDetectColorScheme;
  if (isThemeId(v.preferredDarkColorTheme)) settings.preferredDarkColorTheme = v.preferredDarkColorTheme;
  if (isThemeId(v.preferredLightColorTheme)) settings.preferredLightColorTheme = v.preferredLightColorTheme;
  settings.zoom = sized ? clampZoom(settings.fontSize, v.zoom) : 0;
  return settings;
}

function clampZoom(fontSize: number, zoom: unknown): number {
  if (typeof zoom !== "number" || !Number.isFinite(zoom)) return 0;
  const size = Math.round(fontSize + zoom);
  if (size < FONT_SIZE.min) return FONT_SIZE.min - fontSize;
  if (size > FONT_SIZE.max) return FONT_SIZE.max - fontSize;
  return zoom;
}

/** 旧 `crew-term` cookie → 设置（值坏的那一项用默认值）。 */
export function parseSettings(cookieValue: string | null): TermSettings {
  if (cookieValue === null || cookieValue === "") return { ...DEFAULT_SETTINGS };
  try {
    return sanitize(JSON.parse(decodeURIComponent(cookieValue)));
  } catch {
    return { ...DEFAULT_SETTINGS };
  }
}

/** 终端里实际用的磅数（设置页的「字号」+ 热键缩放）。 */
export function effectiveFontSize(settings: Pick<TermSettings, "fontSize" | "zoom">): number {
  return settings.fontSize + settings.zoom;
}

export type ZoomAction = "in" | "out" | "reset";

/** 热键缩放：每次 1 磅、到 6 / 100 停住，`reset` 回到设置页选的字号。 */
export function zoomed(settings: TermSettings, action: ZoomAction): TermSettings {
  if (action === "reset") return settings.zoom === 0 ? settings : { ...settings, zoom: 0 };
  const size = Math.round(effectiveFontSize(settings) + (action === "in" ? 1 : -1));
  if (size < FONT_SIZE.min || size > FONT_SIZE.max) return settings;
  return { ...settings, zoom: size - settings.fontSize };
}

/** VS Code 的 `line` 在 xterm 里叫 `bar`。 */
export function xtermCursorStyle(style: CursorStyle): "block" | "bar" | "underline" {
  return style === "line" ? "bar" : style;
}
