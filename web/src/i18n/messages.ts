// 网页端的词典与查词（proposal §3.3）。
//
// 词典按「区域.键」扁平合并，中文是源语言：英文缺的 key 回退到中文（proposal §3.3
// 「回退」），所以 W1–W3 分头抽文案时不会互相阻塞。
//
// 和 core.ts 分开的原因：桌面选择页只用 core.ts 的检测、复数、占位符，不引网页词典，
// 否则整份网页文案会打进 desktop/ui 的产物（W4 报告风险 1）。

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
// 带 `.ts` 后缀：messages.test.ts 走 node --experimental-strip-types 直接加载这个文件，
// 那条路径不认无后缀的 import；Vite 与 tsc 都能解析（allowImportingTsExtensions）。
import { fillText, pickMessage, selectPlural } from "./core.ts";
import type { Dict, Lang, Message, Params } from "./core.ts";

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

function render(value: Message, lang: Lang, params?: Params): string {
  const n = params?.["n"];
  const text =
    typeof value === "string" ? value : selectPlural(value, lang, typeof n === "number" ? n : undefined);
  return fillText(text, params);
}

/** 查词并填参数。词典里都没有就返回 key 本身（一眼看出哪里漏了）。 */
export function translate(lang: Lang, key: Key, params?: Params): string {
  const value = pickMessage(DICTS, lang, key);
  if (value === undefined) return key;
  return render(value, lang, params);
}
