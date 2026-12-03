// 「在干什么」与汇报对象在左栏怎么显示（PLAN §4.33：hc 标签 `crew.doing`、`crew.reports_to`）。纯函数，
// `doing.test.ts` 直接测。

import type { ReportTo } from "./api/types";

/** 行里显示的一句：换行、制表压成空格并去掉首尾空白；空的当作没有。 */
export function doingLine(raw: string | null | undefined): string | null {
  const line = (raw ?? "").replace(/\s+/gu, " ").trim();
  return line === "" ? null : line;
}

/**
 * 悬浮提示里的汇报对象：`→ 名字`（没有名字用地址）；不是按标签找到的（标签指向的实例已不在）时
 * 带上来源，好让人知道这是回退。
 */
export function reportsToNote(to: ReportTo | null | undefined): { target: string; fallback: "commander" | "parent" | null } | null {
  if (to === null || to === undefined) return null;
  return { target: to.name ?? to.address, fallback: to.source === "label" ? null : to.source };
}
