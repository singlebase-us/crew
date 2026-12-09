// app.toml 的字段表与纯函数（PLAN §4.36.2、§4.36.4）：键名 ↔ 页面设置对象，`doc` → 各节的原始值、
// 问题列表、改动 → `Op[]`、迁移计划。这里不读文件、不碰 React，也不 import `term/`、`shell/`、`widgets/`
// （`TERM_ALLOWED` 里加了 `prefs`，反向不许，由 `arch.test.ts` 检查），所以字段校验里需要外部数据的两个
// （语言表、主题表）由调用方通过 `Validators` 传进来。
//
// `Op` 的类型只从 `api/appConfig.ts` 取：那条边是 `prefs → api`，`api` 不反过来 import 这里。

import type { AppConfigView, Op } from "../api/appConfig.ts";

export type ThemeName = "system" | "dark" | "light";

export const THEME_NAMES: readonly ThemeName[] = ["system", "dark", "light"];

/** 界面缩放档位（`widgets/fonts.ts` 从这里 re-export，保持一张表）。 */
export const ZOOM_STEPS = [0.5, 0.67, 0.75, 0.8, 0.9, 1, 1.1, 1.25, 1.5, 1.75, 2] as const;

/** 终端字重的字符串写法；整数 100–900（整百）与对应字符串相同（§4.36.2）。 */
export const FONT_WEIGHTS = ["normal", "bold", "100", "200", "300", "400", "500", "600", "700", "800", "900"] as const;

export type FontWeight = (typeof FONT_WEIGHTS)[number];

export const CURSOR_STYLES = ["block", "line", "underline"] as const;

export type CursorStyle = (typeof CURSOR_STYLES)[number];

/** `terminal.gpu_acceleration`（照 VS Code 的 `terminal.integrated.gpuAcceleration`）。 */
export const GPU_ACCELERATION = ["auto", "on", "off"] as const;

export type GpuAcceleration = (typeof GPU_ACCELERATION)[number];

export const FONT_SIZE_RANGE = { min: 6, max: 100 } as const;
export const LINE_HEIGHT_RANGE = { min: 1, max: 3 } as const;
export const LETTER_SPACING_RANGE = { min: -5, max: 20 } as const;

/** `terminal.scrollback` 的默认值：与 serve 的补回上限 5000 相同（§4.36.11 Q1）。 */
export const DEFAULT_SCROLLBACK = 5000;

/** `ui.font` 的族名规则：≤200 字符，不含 `,` `;` `'` `"` `\` 与换行，首尾无空白。 */
export function isFamilyName(value: unknown): value is string {
  return (
    typeof value === "string" && value.length <= 200 && !/[,;'"\\\r\n]/u.test(value) && value.trim() === value
  );
}

/** `terminal.font_family`：族名，或旧版整串 font-family（≤300 字符、无 `;` 与换行）。 */
export function isTermFontFamily(value: unknown): value is string {
  return typeof value === "string" && value.length <= 300 && !/[;\r\n]/u.test(value);
}

export function isZoom(value: unknown): value is number {
  return typeof value === "number" && (ZOOM_STEPS as readonly number[]).includes(value);
}

export function isWeight(value: unknown): value is FontWeight {
  return typeof value === "string" && (FONT_WEIGHTS as readonly string[]).includes(value);
}

export function isCursorStyle(value: unknown): value is CursorStyle {
  return typeof value === "string" && (CURSOR_STYLES as readonly string[]).includes(value);
}

/** 需要外部数据的校验：语言表在 `i18n/core.ts`，终端主题在 `term/themes.ts`。 */
export interface Validators {
  isLang(value: string): boolean;
  isThemeId(value: string): boolean;
}

/** 字段表键（点分，同时就是 `doc` 里的键路径）：`"terminal.theme.dark"` → `["terminal","theme","dark"]`。 */
export const SETTING_KEYS = [
  "ui.lang",
  "ui.theme",
  "ui.font",
  "ui.zoom",
  "terminal.font_family",
  "terminal.font_size",
  "terminal.line_height",
  "terminal.letter_spacing",
  "terminal.font_weight",
  "terminal.font_weight_bold",
  "terminal.cursor_style",
  "terminal.cursor_blink",
  "terminal.scrollback",
  "terminal.gpu_acceleration",
  "terminal.theme.auto_detect",
  "terminal.theme.dark",
  "terminal.theme.light",
  "terminal.theme.fixed",
] as const;

export type SettingKey = (typeof SETTING_KEYS)[number];

/** 每个键的合法值；`ui.lang` 的 `null` 表示文件里没有这个键（跟系统语言）。 */
export interface SettingsValues {
  "ui.lang": string | null;
  "ui.theme": ThemeName;
  "ui.font": string;
  "ui.zoom": number;
  "terminal.font_family": string;
  "terminal.font_size": number;
  "terminal.line_height": number;
  "terminal.letter_spacing": number;
  "terminal.font_weight": FontWeight;
  "terminal.font_weight_bold": FontWeight;
  "terminal.cursor_style": CursorStyle;
  "terminal.cursor_blink": boolean;
  "terminal.scrollback": number;
  "terminal.gpu_acceleration": GpuAcceleration;
  "terminal.theme.auto_detect": boolean;
  "terminal.theme.dark": string;
  "terminal.theme.light": string;
  "terminal.theme.fixed": string;
}

export interface Field {
  /** 点分键，同时是文件里的路径。 */
  key: SettingKey;
  /** 文件里没有该键、或值不合法时用的值。 */
  fallback: SettingsValues[SettingKey];
  /** 原始值 → 合法值；不合法返回 `undefined`。 */
  read(raw: unknown, valid: Validators): SettingsValues[SettingKey] | undefined;
}

function oneOf<T extends string>(options: readonly T[], value: unknown): T | undefined {
  return typeof value === "string" && (options as readonly string[]).includes(value) ? (value as T) : undefined;
}

function inRange(value: unknown, range: { min: number; max: number }, round: boolean): number | undefined {
  if (typeof value !== "number" || !Number.isFinite(value)) return undefined;
  const number = round ? Math.round(value) : value;
  return number >= range.min && number <= range.max ? number : undefined;
}

function weightOf(value: unknown): FontWeight | undefined {
  if (typeof value === "number" && Number.isInteger(value) && value >= 100 && value <= 900 && value % 100 === 0) {
    return String(value) as FontWeight;
  }
  return isWeight(value) ? value : undefined;
}

/**
 * 字段表（§4.36.2）：一个键一行。`ui.lang` 的 `fallback` 是 `null`——文件里没有就跟着系统走；
 * 旧版里存过 `crew-lang` 就是用户明确选过，迁移时照迁（不跟当前系统语言比较）。
 */
export const FIELDS: readonly Field[] = [
  {
    key: "ui.lang",
    fallback: null,
    read: (raw, valid) => (typeof raw === "string" && valid.isLang(raw) ? raw : undefined),
  },
  { key: "ui.theme", fallback: "system", read: (raw) => oneOf(THEME_NAMES, raw) },
  { key: "ui.font", fallback: "", read: (raw) => (isFamilyName(raw) ? raw : undefined) },
  { key: "ui.zoom", fallback: 1, read: (raw) => (isZoom(raw) ? raw : undefined) },
  { key: "terminal.font_family", fallback: "", read: (raw) => (isTermFontFamily(raw) ? raw : undefined) },
  { key: "terminal.font_size", fallback: 13, read: (raw) => inRange(raw, FONT_SIZE_RANGE, true) },
  { key: "terminal.line_height", fallback: 1, read: (raw) => inRange(raw, LINE_HEIGHT_RANGE, false) },
  { key: "terminal.letter_spacing", fallback: 0, read: (raw) => inRange(raw, LETTER_SPACING_RANGE, false) },
  { key: "terminal.font_weight", fallback: "normal", read: weightOf },
  { key: "terminal.font_weight_bold", fallback: "bold", read: weightOf },
  { key: "terminal.cursor_style", fallback: "block", read: (raw) => oneOf(CURSOR_STYLES, raw) },
  { key: "terminal.cursor_blink", fallback: false, read: (raw) => (typeof raw === "boolean" ? raw : undefined) },
  {
    key: "terminal.scrollback",
    fallback: DEFAULT_SCROLLBACK,
    read: (raw) => (typeof raw === "number" && Number.isInteger(raw) && raw >= 0 ? raw : undefined),
  },
  { key: "terminal.gpu_acceleration", fallback: "auto", read: (raw) => oneOf(GPU_ACCELERATION, raw) },
  { key: "terminal.theme.auto_detect", fallback: true, read: (raw) => (typeof raw === "boolean" ? raw : undefined) },
  { key: "terminal.theme.dark", fallback: "crew-dark", read: (raw, valid) => themeOf(raw, valid) },
  { key: "terminal.theme.light", fallback: "crew-light", read: (raw, valid) => themeOf(raw, valid) },
  { key: "terminal.theme.fixed", fallback: "crew-dark", read: (raw, valid) => themeOf(raw, valid) },
];

function themeOf(raw: unknown, valid: Validators): string | undefined {
  return typeof raw === "string" && valid.isThemeId(raw) ? raw : undefined;
}

/** 写进 `set` 的值：数字/字符串/布尔原样（`undefined` 不是合法值）。 */
type FieldValue = string | number | boolean | null;

export const DEFAULT_VALUES: SettingsValues = Object.fromEntries(
  FIELDS.map((field) => [field.key, field.fallback]),
) as unknown as SettingsValues;

/** 一个字段的问题：`bad`（文件里的值不合法，用了默认）或 `ignored`（认识的表里不认识的键）。 */
export type Problem =
  | { kind: "bad"; key: string; raw: unknown; used: FieldValue }
  | { kind: "ignored"; key: string };

export interface ConfigValues {
  values: SettingsValues;
  problems: Problem[];
}

/**
 * 认识的表（§4.36.8：只有这三张表里的不认识的键值得提示，不认识的表不提）。`[keys]` 不在这里：它的条目由
 * `keymap/resolve.ts` 的 `resolveKeymap` 校验与报告（PLAN §4.39.5），prefs 不看。
 */
const KNOWN_TABLES: readonly (readonly string[])[] = [["ui"], ["terminal"], ["terminal", "theme"]];

/** `doc` 里 `path` 处的值；中间层不是表时返回 `undefined`。 */
export function valueAt(doc: Record<string, unknown> | null, path: readonly string[]): unknown {
  let node: unknown = doc;
  for (const part of path) {
    if (typeof node !== "object" || node === null || Array.isArray(node)) return undefined;
    node = (node as Record<string, unknown>)[part];
  }
  return node;
}

function tableAt(doc: Record<string, unknown> | null, path: readonly string[]): Record<string, unknown> | undefined {
  const node = valueAt(doc, path);
  return typeof node === "object" && node !== null && !Array.isArray(node) ? (node as Record<string, unknown>) : undefined;
}

function pathOf(key: string): string[] {
  return key.split(".");
}

/**
 * 认识的表里多出来的键（「此版本忽略」）：只报 `ui`、`terminal`、`terminal.theme` 下的，
 * 别的表整个不提（§4.36.8）。
 */
export function ignoredKeys(doc: Record<string, unknown> | null): Problem[] {
  const problems: Problem[] = [];
  for (const table of KNOWN_TABLES) {
    const node = tableAt(doc, table);
    if (node === undefined) continue;
    const known = new Set(
      FIELDS.filter((field) => field.key.startsWith(`${table.join(".")}.`) && pathOf(field.key).length === table.length + 1).map(
        (field) => pathOf(field.key)[table.length] ?? "",
      ),
    );
    for (const key of Object.keys(node)) {
      const child = [...table, key];
      // `terminal.theme` 自己是一张认识的表，不是 `[terminal]` 里多出来的键。
      if (KNOWN_TABLES.some((t) => t.length === child.length && t.every((part, i) => part === child[i]))) continue;
      if (!known.has(key)) problems.push({ kind: "ignored", key: child.join(".") });
    }
  }
  return problems;
}

/**
 * `doc` → 各字段的值 + 问题：坏值回默认并报（`used` 是用了什么），认识的表里多出来的键报「忽略」。
 * `doc === null`（文件读不出）时全是默认值，问题交给 `view.error` 那边说。
 */
export function readAppConfig(doc: Record<string, unknown> | null, valid: Validators): ConfigValues {
  const values = { ...DEFAULT_VALUES };
  const problems: Problem[] = [];
  for (const field of FIELDS) {
    const raw = valueAt(doc, pathOf(field.key));
    if (raw === undefined) continue;
    const value = field.read(raw, valid);
    if (value === undefined) {
      problems.push({ kind: "bad", key: field.key, raw, used: field.fallback as FieldValue });
      continue;
    }
    (values as Record<string, unknown>)[field.key] = value;
  }
  problems.push(...ignoredKeys(doc));
  return { values, problems };
}

/**
 * 视图 → 值。文件读不出时：运行中保留上一份好的值（`previous`），启动（`previous === null`）用默认值
 * （§4.36.8）。问题列表连同 `view.error` 一起画在设置页顶部的横幅里。
 */
export function resolveAppConfig(
  view: AppConfigView,
  previous: ConfigValues | null,
  valid: Validators,
): ConfigValues {
  if (view.error !== null || view.doc === null) {
    return previous ?? readAppConfig(null, valid);
  }
  return readAppConfig(view.doc, valid);
}

/** 一个键的 `set` 操作：值等于默认也照写（§4.36.2 的写入规则）。 */
export function setOp(key: SettingKey, value: FieldValue): Op {
  return { op: "set", path: pathOf(key), value };
}

/**
 * 一次改动（可以只给动过的键）→ 每个键一条操作；顺序按字段表。
 * `null` 是「没有值」（只有 `ui.lang` 会这样，表示跟随系统）：外壳拒绝 `set` 成 null，所以发 `remove`。
 */
export function opsFor(changes: Partial<SettingsValues>): Op[] {
  const ops: Op[] = [];
  for (const key of SETTING_KEYS) {
    const value = changes[key];
    if (value === undefined) continue;
    ops.push(value === null ? { op: "remove", path: pathOf(key) } : setOp(key, value));
  }
  return ops;
}

/** 在页面上先套改动（写还在排队）：返回新的 `doc`，不改原来的对象。 */
export function applyOps(doc: Record<string, unknown> | null, ops: readonly Op[]): Record<string, unknown> | null {
  if (doc === null) return null;
  const next = structuredClone(doc);
  for (const op of ops) {
    const path = op.path;
    const leaf = path.at(-1);
    if (leaf === undefined || path.length === 0) continue;
    let node = next;
    let ok = true;
    for (const part of path.slice(0, -1)) {
      const child = node[part];
      if (typeof child === "object" && child !== null && !Array.isArray(child)) {
        node = child as Record<string, unknown>;
      } else if (op.op === "set" && (child === undefined || !(part in node))) {
        const created: Record<string, unknown> = {};
        node[part] = created;
        node = created;
      } else {
        ok = false;
        break;
      }
    }
    if (!ok) continue;
    if (op.op === "set") node[leaf] = op.value;
    else delete node[leaf];
  }
  return next;
}

/** 迁移时能带进 app.toml 的候选值（旧 localStorage 解析出来的，键是字段表的键）。 */
export type CandidateValues = Partial<SettingsValues>;

/**
 * app.toml 迁移计划（§4.36.7 第 2–4 步）：只写「与默认不同、文件里还没有」的键；文件读不出时什么都不写，
 * 也不许记标记（`mark === false`）。`doc === {}`（文件不存在）算能解析。
 */
export function planMigration(view: AppConfigView, candidates: CandidateValues): { ops: Op[]; mark: boolean } {
  if (view.error !== null) return { ops: [], mark: false };
  const doc = view.doc ?? {};
  const ops: Op[] = [];
  for (const key of SETTING_KEYS) {
    const value = candidates[key];
    if (value === undefined) continue;
    if (value === DEFAULT_VALUES[key]) continue;
    if (valueAt(doc, pathOf(key)) !== undefined) continue;
    ops.push(setOp(key, value));
  }
  return { ops, mark: true };
}

/**
 * 迁移要读的旧键（§4.36.7、§4.36.2「现在存在哪」）与两个标记。旧键迁移后不删，降级时还留在原值。
 * `termZoom` 不属于 app.toml：`crew-term` 的 `zoom` 拆到它里面（`term/settings.ts` 的 `TERM_ZOOM_KEY`）。
 */
export const LEGACY_KEYS = {
  lang: "crew-lang",
  theme: "crew-theme",
  font: "crew-ui-font",
  zoom: "crew-ui-zoom",
  term: "crew-term",
  termZoom: "crew-term-zoom",
  migrated: "crew-app-toml-migrated",
} as const;

/**
 * 旧 `crew-term` cookie 里的 `zoom`（热键缩放增量，§4.36.7 第 1 步）：有就从 cookie 里搬进
 * `crew-term-zoom`。只认有限数字且非 0（序列化只写与默认不同的键，所以 0 等于没有）。
 */
export function legacyTermZoom(cookie: string | null): number | null {
  if (cookie === null || cookie === "") return null;
  try {
    const parsed: unknown = JSON.parse(decodeURIComponent(cookie));
    if (typeof parsed !== "object" || parsed === null) return null;
    const zoom = (parsed as Record<string, unknown>).zoom;
    return typeof zoom === "number" && Number.isFinite(zoom) && zoom !== 0 ? zoom : null;
  } catch {
    return null;
  }
}
