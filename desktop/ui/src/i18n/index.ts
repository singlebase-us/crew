// 桌面选择页的查词（DESIGN 第 21 条）。
//
// 语言检测、回退、复数、占位符都用 web/src/i18n/core.ts 的同一套；core.ts 不引词典，
// 所以 desktop/ui 的产物里不会混进网页文案。这里只换词典：选择页与托盘共用 zh-CN.ts，
// 托盘三项经外壳的 set_tray_texts 交给 Rust（见 `trayTable`）。
// 不套 React context：这页只有一个组件，语言在挂载前定好，由 main.tsx 传进 App。

import { Fragment, createElement } from "react";
import type { ReactNode } from "react";
// 带 .ts 扩展名：index.test.ts 由 node --test 直接加载，不经打包。
import { detect, fillText, isLang, pickText } from "../../../../web/src/i18n/core.ts";
import type { Lang, Msg, Params, ZhDict } from "../../../../web/src/i18n/core.ts";
import { ZH_CN } from "./zh-CN.ts";

export type TFn = (msg: Msg, params?: Params) => string;

/**
 * 文案里嵌元素（`<code>`、带 id 的 `<span>`）：`{name}` 换成 `slots[name]` 这个节点，
 * 其余按文本原样输出。这样整句话留在词典里，译文可以调整元素的位置。
 */
export type RichFn = (msg: Msg, slots: Readonly<Record<string, ReactNode>>) => ReactNode[];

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

/** 托盘一种语言的三项（与 `desktop/src/tray.rs` 的 `TrayTexts` 同形）。 */
export interface TrayEntry {
  open: string;
  choose: string;
  quit: string;
}

/** 托盘的三句英文原句；外壳自带的英文缺省与它们一致。 */
export const TRAY_OPEN = "Open window";
export const TRAY_CHOOSE = "Switch location";
export const TRAY_QUIT = "Quit";

/**
 * 交给外壳的托盘译文表：英文总有；中文只在词典三项都有时才放，不回退成英文——
 * 半中半英的托盘不如整份英文。没有的语言外壳用内置英文。
 */
export function trayTable(dict: ZhDict = ZH_CN): Record<string, TrayEntry> {
  const table: Record<string, TrayEntry> = { en: { open: TRAY_OPEN, choose: TRAY_CHOOSE, quit: TRAY_QUIT } };
  const open = dict[TRAY_OPEN];
  const choose = dict[TRAY_CHOOSE];
  const quit = dict[TRAY_QUIT];
  if (open !== undefined && choose !== undefined && quit !== undefined) table["zh-CN"] = { open, choose, quit };
  return table;
}

const SLOT = /\{([A-Za-z_][A-Za-z0-9_]*)\}/g;

export function makeI18n(lang: Lang): I18n {
  const text = (msg: Msg, params?: Params): string => {
    const n = params?.["n"];
    return pickText(ZH_CN, lang, msg, typeof n === "number" ? n : undefined);
  };
  const t: TFn = (msg, params) => fillText(text(msg, params), params);
  const rich: RichFn = (msg, slots) => {
    const found = text(msg);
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
