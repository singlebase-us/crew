// 桌面选择页的词典与查词（proposal §3.3「桌面选择页」）。
//
// 语言检测、回退、复数、占位符都用 web/src/i18n/core.ts 的同一套（DESIGN 第 21 条）；
// core.ts 不引词典，所以 desktop/ui 的产物里不会混进网页文案。这里只换词典：选择页一份
// （chooser）+ 托盘一份（tray，经外壳的 set_tray_texts 交给 Rust，见 `trayTable`）。
// 不套 React context：这页只有一个组件，语言在挂载前定好，由 main.tsx 传进 App。

import { Fragment, createElement } from "react";
import type { ReactNode } from "react";
// 带 .ts 扩展名：index.test.ts 由 node --test 直接加载，不经打包。
import { LANGS, detect, fillText, isLang, pickMessage, selectPlural } from "../../../../web/src/i18n/core.ts";
import type { Lang, Message, Params } from "../../../../web/src/i18n/core.ts";
import chooserZh from "./zh-CN/chooser.json" with { type: "json" };
import trayZh from "./zh-CN/tray.json" with { type: "json" };
import chooserEn from "./en/chooser.json" with { type: "json" };
import trayEn from "./en/tray.json" with { type: "json" };

const zhCN = { ...chooserZh, ...trayZh };

/** 选择页与托盘的全部 key；拼错时 tsc 报错。 */
export type Key = keyof typeof zhCN;

// 和网页一样：英文在 W5 之前允许缺 key（回退到中文），多出中文没有的 key 时 tsc 报错。
const enDict: Partial<Record<Key, Message>> = { ...chooserEn, ...trayEn };

export type Dicts = Readonly<Record<Lang, Readonly<Partial<Record<Key, Message>>>>>;

const DICTS: Dicts = {
  "zh-CN": zhCN,
  en: enDict,
};

export type TFn = (key: Key, params?: Params) => string;

/**
 * 文案里嵌元素（`<code>`、带 id 的 `<span>`）：`{name}` 换成 `slots[name]` 这个节点，
 * 其余按文本原样输出。这样整句话留在词典里，译文可以调整元素的位置。
 */
export type RichFn = (key: Key, slots: Readonly<Record<string, ReactNode>>) => ReactNode[];

export interface I18n {
  lang: Lang;
  t: TFn;
  rich: RichFn;
}

/**
 * 选择页的语言：外壳转述的 `ui_lang`（网页上次的 `crew-lang`）> `navigator.languages` > 英文。
 * 选择页读不到网页的 cookie（不同源），所以靠外壳转述。
 */
export function chooserLang(uiLang: string | null, languages: readonly string[]): Lang {
  if (isLang(uiLang)) return uiLang;
  return detect({ languages });
}

/** 托盘一种语言的两项（与 `desktop/src/tray.rs` 的 `TrayTexts` 同形）。 */
export interface TrayEntry {
  choose: string;
  quit: string;
}

/**
 * 交给外壳的托盘译文表：只放词典里本语言确实有值的语言，不走回退链——
 * 否则英文缺译时会把中文当成 en 交出去（proposal §3.3.1）。没有的语言外壳用内置英文。
 */
export function trayTable(dicts: Dicts = DICTS): Record<string, TrayEntry> {
  const table: Record<string, TrayEntry> = {};
  for (const lang of LANGS) {
    const choose = dicts[lang]["tray.choose_label"];
    const quit = dicts[lang]["tray.quit_label"];
    if (typeof choose === "string" && typeof quit === "string") table[lang] = { choose, quit };
  }
  return table;
}

function text(lang: Lang, key: Key, params?: Params): string | undefined {
  const value = pickMessage(DICTS, lang, key);
  if (value === undefined) return undefined;
  if (typeof value === "string") return value;
  const n = params?.["n"];
  return selectPlural(value, lang, typeof n === "number" ? n : undefined);
}

const SLOT = /\{([A-Za-z_][A-Za-z0-9_]*)\}/g;

export function makeI18n(lang: Lang): I18n {
  const t: TFn = (key, params) => {
    const found = text(lang, key, params);
    return found === undefined ? key : fillText(found, params);
  };
  const rich: RichFn = (key, slots) => {
    const found = text(lang, key);
    if (found === undefined) return [key];
    const out: ReactNode[] = [];
    let last = 0;
    for (const match of found.matchAll(SLOT)) {
      const name = match[1] ?? "";
      if (!Object.hasOwn(slots, name)) continue;
      if (match.index > last) out.push(found.slice(last, match.index));
      // 同一个节点可能出现两次（wsl_note 里的 `~`），按位置给 key。
      out.push(createElement(Fragment, { key: out.length }, slots[name]));
      last = match.index + match[0].length;
    }
    if (last < found.length) out.push(found.slice(last));
    return out;
  };
  return { lang, t, rich };
}
