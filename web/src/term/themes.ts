// 终端配色（PLAN §4.23）：预装主题一个一个放在 `themes/*.json`，格式照 VS Code 颜色主题
// （`name`、`type`、`colors` 里用 `terminal.*` 键），所以以后能直接从 VS Code 主题里拷颜色。
// 出处与许可写在每个文件的 `$source` / `license` 和 `themes/README.md`。
//
// 静态 import：Vite 把 JSON 打进 app.js（单 chunk，不在运行时 fetch，CSP 不用放宽）。
// 纯数据 + 纯函数模块，`web-test` 直接测。

import type { ITheme } from "@xterm/xterm";
import atomDark from "./themes/atom-dark.json" with { type: "json" };
import crewDark from "./themes/crew-dark.json" with { type: "json" };
import crewLight from "./themes/crew-light.json" with { type: "json" };
import dracula from "./themes/dracula.json" with { type: "json" };
import rosePine from "./themes/rose-pine.json" with { type: "json" };
import rosePineDawn from "./themes/rose-pine-dawn.json" with { type: "json" };
import rosePineMoon from "./themes/rose-pine-moon.json" with { type: "json" };
import solarizedDark from "./themes/solarized-dark.json" with { type: "json" };
import solarizedLight from "./themes/solarized-light.json" with { type: "json" };
import tangoDark from "./themes/tango-dark.json" with { type: "json" };

/** VS Code 颜色主题文件里用得到的部分；其余键（`$source`、`tokenColors`…）不看。 */
export interface VsColorTheme {
  name?: unknown;
  type?: unknown;
  colors?: unknown;
}

export interface TermTheme {
  /** 文件名（不带 `.json`），存进设置的就是它。 */
  id: string;
  /** 主题的专名，不翻译。 */
  name: string;
  dark: boolean;
  colors: ITheme;
}

/** xterm 的 16 色键，按 ANSI 顺序：黑 红 绿 黄 蓝 品红 青 白，再是对应的亮色。 */
export const ANSI_KEYS = [
  "black",
  "red",
  "green",
  "yellow",
  "blue",
  "magenta",
  "cyan",
  "white",
  "brightBlack",
  "brightRed",
  "brightGreen",
  "brightYellow",
  "brightBlue",
  "brightMagenta",
  "brightCyan",
  "brightWhite",
] as const;

/** 和 `ANSI_KEYS` 一一对应的 VS Code 键：`black` → `terminal.ansiBlack`。 */
export function vsAnsiKey(key: (typeof ANSI_KEYS)[number]): string {
  return `terminal.ansi${key[0]?.toUpperCase() ?? ""}${key.slice(1)}`;
}

/**
 * 主题里缺的键用 VS Code 自己的默认值（`terminalColorRegistry.ts`、`editor.background`、
 * `editor.selectionBackground` 的注册默认值，按 `type` 分明暗）：16 色就是 crew 暗 / 亮两个文件里那 16 色。
 */
const FALLBACK = {
  dark: { background: "#1E1E1E", foreground: "#CCCCCC", selectionBackground: "#264F78", file: crewDark },
  light: { background: "#FFFFFF", foreground: "#333333", selectionBackground: "#ADD6FF", file: crewLight },
} as const;

const COLOR = /^#(?:[0-9a-f]{3,4}|[0-9a-f]{6}|[0-9a-f]{8})$/i;

function colorsOf(file: VsColorTheme): Record<string, unknown> {
  const colors = file.colors;
  return typeof colors === "object" && colors !== null && !Array.isArray(colors) ? (colors as Record<string, unknown>) : {};
}

/** 按顺序取第一个合法的颜色值（`#rgb`、`#rgba`、`#rrggbb`、`#rrggbbaa`）。 */
function first(colors: Record<string, unknown>, keys: readonly string[]): string | undefined {
  for (const key of keys) {
    const value = colors[key];
    if (typeof value === "string" && COLOR.test(value)) return value;
  }
  return undefined;
}

/** VS Code 的 `type`：`light` / `hcLight` 是亮色，其余（`dark`、`hcDark`、缺省）当暗色。 */
export function isDarkType(type: unknown): boolean {
  return type !== "light" && type !== "hcLight";
}

/**
 * VS Code 颜色主题 → xterm 的 `ITheme`，取值顺序照 VS Code 终端自己的做法：
 * 背景 `terminal.background` → `panel.background` → `editor.background`；
 * 光标 `terminalCursor.foreground` → 前景；光标下的字 `terminalCursor.background` → 背景；
 * 选区 `terminal.selectionBackground` → `editor.selectionBackground`；缺的或不是颜色的都回退到默认值。
 */
export function toXtermTheme(file: VsColorTheme): ITheme {
  const colors = colorsOf(file);
  const fallback = isDarkType(file.type) ? FALLBACK.dark : FALLBACK.light;
  const fallbackColors = colorsOf(fallback.file);
  const background = first(colors, ["terminal.background", "panel.background", "editor.background"]) ?? fallback.background;
  const foreground = first(colors, ["terminal.foreground"]) ?? fallback.foreground;
  const theme: ITheme = {
    background,
    foreground,
    cursor: first(colors, ["terminalCursor.foreground"]) ?? foreground,
    cursorAccent: first(colors, ["terminalCursor.background"]) ?? background,
    selectionBackground: first(colors, ["terminal.selectionBackground", "editor.selectionBackground"]) ?? fallback.selectionBackground,
  };
  for (const key of ANSI_KEYS) {
    const value = first(colors, [vsAnsiKey(key)]) ?? first(fallbackColors, [vsAnsiKey(key)]);
    if (value !== undefined) theme[key] = value;
  }
  return theme;
}

function load(id: string, file: VsColorTheme): TermTheme {
  return { id, name: typeof file.name === "string" ? file.name : id, dark: isDarkType(file.type), colors: toXtermTheme(file) };
}

export const CREW_DARK = load("crew-dark", crewDark);
export const CREW_LIGHT = load("crew-light", crewLight);

/** 预装的全部主题，顺序即设置页下拉框的顺序。 */
export const THEMES: readonly TermTheme[] = [
  CREW_DARK,
  CREW_LIGHT,
  load("rose-pine", rosePine),
  load("rose-pine-moon", rosePineMoon),
  load("rose-pine-dawn", rosePineDawn),
  load("tango-dark", tangoDark),
  load("atom-dark", atomDark),
  load("solarized-dark", solarizedDark),
  load("solarized-light", solarizedLight),
  load("dracula", dracula),
];

export function isThemeId(value: unknown): value is string {
  return THEMES.some((entry) => entry.id === value);
}

/**
 * 设置里和配色有关的四项，照 VS Code 取名：`colorTheme`（`workbench.colorTheme`）、
 * `autoDetectColorScheme`（`window.autoDetectColorScheme`：跟随界面明暗）、
 * `preferredDarkColorTheme` / `preferredLightColorTheme`（跟随时分别用哪套）。
 */
export interface ThemeChoice {
  colorTheme: string;
  autoDetectColorScheme: boolean;
  preferredDarkColorTheme: string;
  preferredLightColorTheme: string;
}

/** 设置 + 当前界面明暗 → 实际用的主题；认不出的 id 用 crew 暗 / 亮（跟随时按界面，不跟随时按 crew 暗）。 */
export function resolveTheme(choice: ThemeChoice, ui: "light" | "dark"): TermTheme {
  const find = (id: string, fallback: TermTheme) => THEMES.find((entry) => entry.id === id) ?? fallback;
  if (!choice.autoDetectColorScheme) return find(choice.colorTheme, CREW_DARK);
  return ui === "light" ? find(choice.preferredLightColorTheme, CREW_LIGHT) : find(choice.preferredDarkColorTheme, CREW_DARK);
}
