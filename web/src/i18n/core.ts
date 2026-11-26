// 前端 i18n 的核心：语言检测、查词、复数、日期格式（DESIGN 第 21 条）。
//
// 英文是源，直接写在代码里；中文词典以英文原句为 key，缺哪条就显示英文（照 Kanzo 的做法）。
// 这里不碰 DOM、不引依赖、不认识任何一本词典，所以 `node --test` 能直接跑 core.test.ts，
// 桌面选择页也能只引这一份（网页词典在 zh-CN.ts）。写 cookie、改 `<html lang>` 和
// `document.title` 在 I18nProvider.tsx 与 main.tsx 里。

export type Lang = "zh-CN" | "en";

/** 全部语言，顺序即 `Topbar` 切换按钮的顺序。 */
export const LANGS: readonly Lang[] = ["zh-CN", "en"];

/** 源语言：英文写在代码里，词典里找不到时就显示它。 */
export const SOURCE_LANG: Lang = "en";

/** 检测不到任何线索时的默认语言（Q4）。 */
export const DEFAULT_LANG: Lang = "en";

/** 界面语言的选择存在这个 cookie 里（不是 localStorage：外壳每次换端口，localStorage 会丢）。 */
export const LANG_COOKIE = "crew-lang";

/**
 * 一条界面文案（英文原句）：普通文案，或 `[单数, 复数]` 两种形式（数值由参数 `n` 决定）。
 * 中文词典按复数形（第二项）查。
 */
export type Msg = string | readonly [one: string, other: string];

/** 中文词典：英文原句 → 中文。 */
export type ZhDict = Readonly<Record<string, string>>;

/** `t()` 的插值参数，对应文案里的 `{name}`。 */
export type Params = Readonly<Record<string, string | number>>;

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

/** 英文按 `Intl.PluralRules("en")` 挑单复数；没传 `n` 或不是数时用复数形，不抛错。 */
export function selectPlural(msg: Msg, n: number | undefined): string {
  if (typeof msg === "string") return msg;
  if (n === undefined || !Number.isFinite(n)) return msg[1];
  return new Intl.PluralRules("en").select(n) === "one" ? msg[0] : msg[1];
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
      console.warn(`i18n: missing parameter {${name}} in: ${text}`);
    }
    return whole;
  });
}

/** 查词不填参数：中文界面查词典（复数按第二项），找不到或英文界面就用英文原句。 */
export function pickText(dict: ZhDict, lang: Lang, msg: Msg, n?: number): string {
  if (lang === "zh-CN") {
    const zh = dict[typeof msg === "string" ? msg : msg[1]];
    if (zh !== undefined) return zh;
  }
  return selectPlural(msg, n);
}

/** 查词并填 `{name}` 参数；复数看参数 `n`。 */
export function localize(dict: ZhDict, lang: Lang, msg: Msg, params?: Params): string {
  const n = params?.["n"];
  return fillText(pickText(dict, lang, msg, typeof n === "number" ? n : undefined), params);
}

/**
 * 按界面语言格式化时刻（记忆的创建时间、协作图的日志时间）。
 * 不能用无参 `toLocale*()`：那样跟系统语言走，跟界面语言不一致，`scripts/i18n.mjs check` 会拦。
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
