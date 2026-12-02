// 标签上的名字（§4.26 交互模型 v2 S1）：左上第一格的名字；分屏时加「+n」（另外还有几格）。不跟着聚焦变，
// 点一下别的格子标签不改名（v1 跟着聚焦变，用户以为切了标签）。名字怎么取由调用方给（`label`）。
//
// 用户起的名字（用户 2026-12-02，照 herdr 的标签重命名）优先：起了名就只显示它，不再拼「+n」——
// 那是用户自己起的名字，分屏了几格也不该改它。清空名字回到这套自动规则。

import { type Content, type Sheet, sheetContent } from "../model/sheets.ts";

export function sheetName(sheet: Sheet, label: (content: Content) => string): string {
  if (sheet.title !== null) return sheet.title;
  const shown = sheetContent(sheet);
  if (shown === null) return sheet.id;
  const name = label(shown.content);
  return shown.others === 0 ? name : `${name} +${shown.others}`;
}
