// 选主题（ADR 0009 §3.10、§3.11）：明暗模式（`ui.theme`）+ 系统明暗 → 这一刻生效的界面主题与它的 13 个颜色变量。
// 纯函数，不碰 DOM、不读设置：选择由调用方（`shell/theme.ts` 的 `watchTheme`）传进来。
//
// S1 只有内置的 crew Dark / crew Light（`schemes/crew.json`）；用户主题文件、`ui.scheme.*` 与终端配色在 S3、S5。

import crew from "./schemes/crew.json" with { type: "json" };
import { CSS_TOKENS, type CssColors, type CssToken, isColor } from "./tokens.ts";

export type Appearance = "dark" | "light";
/** 设置里选的明暗模式：`system` 就是「跟随系统」。 */
export type Mode = Appearance | "system";

export interface ResolvedTheme {
  /** 主题名（`crew Dark`）。 */
  name: string;
  /** 主题自己声明的明暗：`<html data-theme>`（→ `color-scheme`）与外壳的窗口底色都取它，不取明暗模式（ADR 0009 §3.11）。 */
  appearance: Appearance;
  css: CssColors;
}

interface ThemeEntry {
  name: string;
  appearance: string;
  style: Readonly<Record<string, unknown>>;
}

interface ThemeFamily {
  themes: readonly ThemeEntry[];
}

/**
 * 主题族里按明暗取第一个主题，把 13 个变量读出来；缺键或值不是颜色时返回 `null`。
 * 内置文件写全了（`resolve.test.ts` 盯着），所以运行时不会走到 `null`。
 */
export function themeOf(family: ThemeFamily, appearance: Appearance): ResolvedTheme | null {
  const entry = family.themes.find((theme) => theme.appearance === appearance);
  if (entry === undefined) return null;
  const css: Partial<Record<CssToken, string>> = {};
  for (const [token, key] of CSS_TOKENS) {
    const value = entry.style[key];
    if (!isColor(value)) return null;
    css[token] = value;
  }
  return { name: entry.name, appearance, css: css as CssColors };
}

function builtin(appearance: Appearance): ResolvedTheme {
  const theme = themeOf(crew, appearance);
  // 开发者不变量：内置文件缺键是构建前就该被测试拦下的错，用户看不到，不进词典。
  if (theme === null) throw new Error(`theme/schemes/crew.json has no complete ${appearance} theme`);
  return theme;
}

/** 内置的 crew 两套，模块加载时读一次（回退的基准，不经注册表，ADR 0009 §3.8「重名」）。 */
export const CREW: Readonly<Record<Appearance, ResolvedTheme>> = { dark: builtin("dark"), light: builtin("light") };

/** 明暗模式 + 系统现在是不是深色 → 生效的主题。 */
export function resolveTheme(mode: Mode, systemDark: boolean): ResolvedTheme {
  const appearance: Appearance = mode === "system" ? (systemDark ? "dark" : "light") : mode;
  return CREW[appearance];
}

/** 两次结果画出来是不是一样（名字、明暗、13 个值都相同）。 */
export function sameTheme(a: ResolvedTheme, b: ResolvedTheme): boolean {
  if (a === b) return true;
  return a.name === b.name && a.appearance === b.appearance && CSS_TOKENS.every(([token]) => a.css[token] === b.css[token]);
}
