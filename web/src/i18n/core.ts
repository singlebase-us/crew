// 前端 i18n 的核心：语言检测、查词、复数、日期格式（proposal §3.3）。
//
// 这里不碰 DOM、不引依赖，所以 `node --test` 能直接跑 core.test.ts；写 cookie、改
// `<html lang>` 和 `document.title` 在 I18nProvider.tsx 与 main.tsx 里。
//
// 词典按「区域.键」扁平合并，中文是源语言：英文缺的 key 回退到中文（proposal §3.3
// 「回退」），所以 W1–W3 分头抽文案时不会互相阻塞。

import commonZh from "./zh-CN/common.json" with { type: "json" };
import dialogsZh from "./zh-CN/dialogs.json" with { type: "json" };
import docsZh from "./zh-CN/docs.json" with { type: "json" };
import flowZh from "./zh-CN/flow.json" with { type: "json" };
import memoryZh from "./zh-CN/memory.json" with { type: "json" };
import shellZh from "./zh-CN/shell.json" with { type: "json" };
import staffZh from "./zh-CN/staff.json" with { type: "json" };
import commonEn from "./en/common.json" with { type: "json" };
import dialogsEn from "./en/dialogs.json" with { type: "json" };
import docsEn from "./en/docs.json" with { type: "json" };
import flowEn from "./en/flow.json" with { type: "json" };
import memoryEn from "./en/memory.json" with { type: "json" };
import shellEn from "./en/shell.json" with { type: "json" };
import staffEn from "./en/staff.json" with { type: "json" };

export type Lang = "zh-CN" | "en";

/** 全部语言，顺序即 `Topbar` 切换按钮的顺序。 */
export const LANGS: readonly Lang[] = ["zh-CN", "en"];

/** 源语言（Q9）：中文。查词时找不到当前语言的值就回退到它。 */
export const SOURCE_LANG: Lang = "zh-CN";

/** 检测不到任何线索时的默认语言（Q4）。 */
export const DEFAULT_LANG: Lang = "en";

/** 界面语言的选择存在这个 cookie 里（不是 localStorage：外壳每次换端口，localStorage 会丢）。 */
export const LANG_COOKIE = "crew-lang";

/** 词典里的一个值：普通文案，或按复数形式分支的对象（数值由 `n` 决定）。 */
export type Plural = { one?: string; other: string };
export type Message = string | Plural;

/** 扁平词典：key 带区域前缀，例如 `shell.document_title`。 */
export type Dict = Readonly<Record<string, Message>>;

/** `t()` 的插值参数，对应文案里的 `{name}`。 */
export type Params = Readonly<Record<string, string | number>>;

const zhCN = {
  ...commonZh,
  ...dialogsZh,
  ...docsZh,
  ...flowZh,
  ...memoryZh,
  ...shellZh,
  ...staffZh,
};

/** 所有 key 的联合类型：`t()` 的参数类型，拼错的 key 由 tsc 报错。 */
export type Key = keyof typeof zhCN;

const zhDict: Dict = zhCN;

// W5 之前英文允许只翻了一部分（`Partial`），缺的 key 回退到中文；W5 收紧成 `Record`。
// 这里写成 `Partial<Record<Key, …>>` 还有个作用：英文词典里出现中文没有的 key 时 tsc 报错。
const enDict: Partial<Record<Key, Message>> = {
  ...commonEn,
  ...dialogsEn,
  ...docsEn,
  ...flowEn,
  ...memoryEn,
  ...shellEn,
  ...staffEn,
};

/** 语言名到词典。新增语言时这里和 `Lang` 一起改。 */
const DICTS: Readonly<Record<Lang, Readonly<Partial<Record<Key, Message>>>>> = {
  "zh-CN": zhDict,
  en: enDict,
};

export function isLang(value: string | null | undefined): value is Lang {
  return value === "zh-CN" || value === "en";
}

/**
 * 从 cookie 原文里取一个值。`document.cookie` 是 `"a=1; crew-lang=en"` 这种串。
 * 按名字精确匹配，`crew-langx=en` 不算命中。
 */
export function readCookie(rawCookie: string, name: string): string | null {
  for (const part of rawCookie.split(";")) {
    const eq = part.indexOf("=");
    if (eq < 0) continue;
    if (part.slice(0, eq).trim() !== name) continue;
    return part.slice(eq + 1).trim();
  }
  return null;
}

/** 把一个 BCP 47 标签映射到界面语言：`zh*` → zh-CN，`en*` → en，其余返回 `null`。 */
export function langFromTag(tag: string): Lang | null {
  const lower = tag.trim().toLowerCase();
  if (lower.startsWith("zh")) return "zh-CN";
  if (lower.startsWith("en")) return "en";
  return null;
}

export interface LangSources {
  /** `document.cookie` 的原文。 */
  cookie?: string | undefined;
  /** `navigator.languages`（或 `navigator.language` 包成数组）。 */
  languages?: readonly string[] | undefined;
}

/**
 * 选界面语言：cookie > `navigator.languages` 里第一个 zh* / en* > 英文。
 * 参数都从外面传，好让 `node --test` 覆盖每一种来源。
 */
export function detect(sources: LangSources = {}): Lang {
  const fromCookie = readCookie(sources.cookie ?? "", LANG_COOKIE);
  if (isLang(fromCookie)) return fromCookie;
  for (const tag of sources.languages ?? []) {
    const lang = langFromTag(tag);
    if (lang !== null) return lang;
  }
  return DEFAULT_LANG;
}

/**
 * 按复数形式挑一个值：`Intl.PluralRules(lang).select(n)`，没有对应形式就用 `other`
 * （中文只写 `other`）。没有传 `n` 时也退回 `other`，不抛错。
 */
export function selectPlural(forms: Plural, lang: Lang, n: number | undefined): string {
  if (n === undefined || !Number.isFinite(n)) return forms.other;
  const form = new Intl.PluralRules(lang).select(n);
  const picked = (forms as Readonly<Record<string, string | undefined>>)[form];
  return picked ?? forms.other;
}

// 同一个参数名只提醒一次：一个漏传的占位符会出现在很多行里，刷屏反而没人看。
const warned = new Set<string>();

/**
 * 填 `{name}` 占位符。缺参数时原样留着 `{name}`（截图里一眼能看出来），开发构建下提醒一句。
 */
export function fillText(text: string, params?: Params): string {
  return text.replace(/\{([A-Za-z_][A-Za-z0-9_]*)\}/g, (whole: string, name: string) => {
    const value = params?.[name];
    if (value !== undefined) return String(value);
    if (import.meta.env?.DEV === true && !warned.has(name)) {
      warned.add(name);
      console.warn(`i18n: 文案缺参数 {${name}}：${text}`);
    }
    return whole;
  });
}

function render(value: Message, lang: Lang, params?: Params): string {
  const text = typeof value === "string" ? value : selectPlural(value, lang, readN(params));
  return fillText(text, params);
}

function readN(params?: Params): number | undefined {
  const n = params?.["n"];
  return typeof n === "number" ? n : undefined;
}

/**
 * 查词：先当前语言，再源语言；都没有返回 `undefined`。
 * 词典是参数而不是模块常量，这样「回退」能单独测（W1–W5 的词典缺 key 时行为不变）。
 */
export function pickMessage(
  dicts: Readonly<Record<Lang, Readonly<Partial<Record<string, Message>>>>>,
  lang: Lang,
  key: string,
): Message | undefined {
  return dicts[lang][key] ?? dicts[SOURCE_LANG][key];
}

/** 查词并填参数。词典里都没有就返回 key 本身（一眼看出哪里漏了）。 */
export function translate(lang: Lang, key: Key, params?: Params): string {
  const value = pickMessage(DICTS, lang, key);
  if (value === undefined) return key;
  return render(value, lang, params);
}

/**
 * 按界面语言格式化时刻（记忆的创建时间、协作图的日志时间）。
 * 不能用无参 `toLocale*()`：那样跟系统语言走，跟界面语言不一致，`scripts/i18n.mjs` 会拦。
 */
export function fmtDateTime(lang: Lang, ms: number): string {
  return new Intl.DateTimeFormat(lang, {
    year: "numeric",
    month: "2-digit",
    day: "2-digit",
    hour: "2-digit",
    minute: "2-digit",
    second: "2-digit",
    hour12: false,
  }).format(ms);
}
