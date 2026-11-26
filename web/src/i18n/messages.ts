// 网页端的查词（DESIGN 第 21 条）：英文原句写在调用处，中文从 zh-CN.ts 取，缺了显示英文。
//
// 和 core.ts 分开的原因：桌面选择页只用 core.ts 的检测、复数、占位符，不引网页词典，
// 否则整份网页文案会打进 desktop/ui 的产物。

// 带 `.ts` 后缀：messages.test.ts 走 node --experimental-strip-types 直接加载这个文件，
// 那条路径不认无后缀的 import；Vite 与 tsc 都能解析（allowImportingTsExtensions）。
import { localize } from "./core.ts";
import type { Lang, Msg, Params } from "./core.ts";
import { ZH_CN } from "./zh-CN.ts";

/**
 * 页面标题。各语言必须不同：标题跟着语言变是桌面外壳刷新托盘语言的信号（I18nProvider 的
 * `applyLang`），messages.test.ts 守着这一点。
 */
export const DOCUMENT_TITLE = "crew staff management";

/** 按界面语言取文案并填参数。 */
export function translate(lang: Lang, msg: Msg, params?: Params): string {
  return localize(ZH_CN, lang, msg, params);
}
