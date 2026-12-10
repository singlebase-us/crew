// 主题 token（ADR 0009 §3.3）：`app.css` 与组件只认这 13 个颜色变量；每个变量对应主题文件（Zed 主题 JSON）
// 里的一个键。纯数据，不 import 别的目录：`theme/` 是叶子层，键名变了只改这里。

/** CSS 变量 → 主题文件里的键（12 个 Zed 键 + `crew.shadow`）。顺序就是写进 `<html>` 的顺序。 */
export const CSS_TOKENS = [
  ["--bg", "editor.background"],
  ["--panel", "panel.background"],
  ["--panel2", "element.hover"],
  ["--line", "border.variant"],
  ["--line2", "border"],
  ["--fg", "text"],
  ["--muted", "text.muted"],
  ["--faint", "text.placeholder"],
  ["--accent", "text.accent"],
  ["--w", "info"],
  ["--b", "error"],
  ["--d", "success"],
  ["--shadow", "crew.shadow"],
] as const;

export type CssToken = (typeof CSS_TOKENS)[number][0];
export type UiKey = (typeof CSS_TOKENS)[number][1];

/** 一个主题解析出来的 13 个变量值。 */
export type CssColors = Readonly<Record<CssToken, string>>;

/** 主题里的 16 个终端色键（`terminal.ansi.*`），终端配色在 S3 才从这里读。 */
export const ANSI_NAMES = ["black", "red", "green", "yellow", "blue", "magenta", "cyan", "white"] as const;
export const TERMINAL_ANSI_KEYS: readonly string[] = [
  ...ANSI_NAMES.map((name) => `terminal.ansi.${name}`),
  ...ANSI_NAMES.map((name) => `terminal.ansi.bright_${name}`),
];

/** 主题文件只收这几种写法（ADR 0009 §3.8）：`#rgb`、`#rgba`、`#rrggbb`、`#rrggbbaa`。 */
export function isColor(value: unknown): value is string {
  return typeof value === "string" && /^#(?:[0-9a-f]{3,4}|[0-9a-f]{6}|[0-9a-f]{8})$/iu.test(value);
}
