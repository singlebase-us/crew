// 终端配色（PLAN §4.23）：每套都是完整的 16 色 ANSI + 前景 / 背景 / 光标 / 选区。
// 纯数据模块，`web-test` 直接测。
//
// 出处（都是 MIT 许可，配色值原样抄录，没有改动）：
// - 「crew 暗 / 亮」的 16 色：VS Code `src/vs/workbench/contrib/terminal/common/terminalColorRegistry.ts`
//   的 `dark` / `light` 默认值；选区：VS Code 默认 Dark+ / Light+ 的 `editor.selectionBackground`。
//   Copyright (c) Microsoft Corporation，MIT。前景 / 背景取 crew 自己的 `--fg` / `--bg`（app.css），
//   终端和界面连成一片。
// - Solarized Dark / Light：VS Code 内置扩展 `extensions/theme-solarized-{dark,light}` 的
//   `terminal.*`、`editor.*` 颜色。Copyright (c) Microsoft Corporation，MIT；配色设计 Ethan Schoonover。
// - Dracula：github.com/dracula/visual-studio-code `src/dracula.yml`。Copyright (c) 2016 Dracula Theme，MIT。
// - Nord：github.com/nordtheme/visual-studio-code `themes/nord-color-theme.json`。
//   Copyright (c) 2016-present Sven Greb，MIT。

import type { ITheme } from "@xterm/xterm";

/** 16 色按 ANSI 顺序：黑 红 绿 黄 蓝 品红 青 白，再是对应的亮色。 */
type Ansi16 = readonly [string, string, string, string, string, string, string, string, string, string, string, string, string, string, string, string];

export interface TermTheme {
  id: string;
  /** 配色的专名，不翻译。 */
  name: string;
  dark: boolean;
  colors: ITheme;
}

const ANSI_KEYS = [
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

function theme(
  id: string,
  name: string,
  dark: boolean,
  base: { background: string; foreground: string; cursor: string; selectionBackground: string },
  ansi: Ansi16,
): TermTheme {
  const colors: ITheme = { ...base, cursorAccent: base.background };
  ANSI_KEYS.forEach((key, index) => {
    const value = ansi[index];
    if (value !== undefined) colors[key] = value;
  });
  return { id, name, dark, colors };
}

const VSCODE_DARK: Ansi16 = [
  "#000000", "#cd3131", "#0DBC79", "#e5e510", "#2472c8", "#bc3fbc", "#11a8cd", "#e5e5e5",
  "#666666", "#f14c4c", "#23d18b", "#f5f543", "#3b8eea", "#d670d6", "#29b8db", "#e5e5e5",
];
const VSCODE_LIGHT: Ansi16 = [
  "#000000", "#cd3131", "#107C10", "#949800", "#0451a5", "#bc05bc", "#0598bc", "#555555",
  "#666666", "#f14c4c", "#14CE14", "#b5ba00", "#3b8eea", "#d670d6", "#29b8db", "#a5a5a5",
];
const SOLARIZED: Ansi16 = [
  "#073642", "#dc322f", "#859900", "#b58900", "#268bd2", "#d33682", "#2aa198", "#eee8d5",
  "#002b36", "#cb4b16", "#586e75", "#657b83", "#839496", "#6c71c4", "#93a1a1", "#fdf6e3",
];

export const CREW_DARK = theme(
  "crew-dark",
  "crew Dark",
  true,
  { background: "#0B0C0E", foreground: "#E7E9EC", cursor: "#E7E9EC", selectionBackground: "#264F78" },
  VSCODE_DARK,
);
export const CREW_LIGHT = theme(
  "crew-light",
  "crew Light",
  false,
  { background: "#F6F7F9", foreground: "#1F2328", cursor: "#1F2328", selectionBackground: "#ADD6FF" },
  VSCODE_LIGHT,
);

/** 内置的全部配色，顺序即设置页下拉框的顺序。 */
export const THEMES: readonly TermTheme[] = [
  CREW_DARK,
  CREW_LIGHT,
  theme(
    "solarized-dark",
    "Solarized Dark",
    true,
    { background: "#002B36", foreground: "#839496", cursor: "#D30102", selectionBackground: "#274642" },
    SOLARIZED,
  ),
  theme(
    "solarized-light",
    "Solarized Light",
    false,
    { background: "#FDF6E3", foreground: "#657B83", cursor: "#657B83", selectionBackground: "#EEE8D5" },
    SOLARIZED,
  ),
  theme(
    "dracula",
    "Dracula",
    true,
    { background: "#282A36", foreground: "#F8F8F2", cursor: "#F8F8F2", selectionBackground: "#44475A" },
    [
      "#21222C", "#FF5555", "#50FA7B", "#F1FA8C", "#BD93F9", "#FF79C6", "#8BE9FD", "#F8F8F2",
      "#6272A4", "#FF6E6E", "#69FF94", "#FFFFA5", "#D6ACFF", "#FF92DF", "#A4FFFF", "#FFFFFF",
    ],
  ),
  theme(
    "nord",
    "Nord",
    true,
    { background: "#2e3440", foreground: "#d8dee9", cursor: "#d8dee9", selectionBackground: "#434c5ecc" },
    [
      "#3b4252", "#bf616a", "#a3be8c", "#ebcb8b", "#81a1c1", "#b48ead", "#88c0d0", "#e5e9f0",
      "#4c566a", "#bf616a", "#a3be8c", "#ebcb8b", "#81a1c1", "#b48ead", "#8fbcbb", "#eceff4",
    ],
  ),
];

/** 设置里的配色：`auto` = 跟随界面明暗（亮色界面用 crew Light，暗色用 crew Dark）。 */
export const AUTO_THEME = "auto";

export function isThemeChoice(value: unknown): value is string {
  return value === AUTO_THEME || THEMES.some((entry) => entry.id === value);
}

/** 设置里的选择 + 当前界面明暗 → 实际用的配色；认不出的选择当作 `auto`。 */
export function resolveTheme(choice: string, ui: "light" | "dark"): TermTheme {
  const found = THEMES.find((entry) => entry.id === choice);
  if (found !== undefined) return found;
  return ui === "light" ? CREW_LIGHT : CREW_DARK;
}

export { ANSI_KEYS };
