// 「在干什么」在左栏怎么显示（PLAN §4.33：hc 标签 `crew.doing`）。纯函数，
// `doing.test.ts` 直接测。

/** 行里显示的一句：换行、制表压成空格并去掉首尾空白；空的当作没有。 */
export function doingLine(raw: string | null | undefined): string | null {
  const line = (raw ?? "").replace(/\s+/gu, " ").trim();
  return line === "" ? null : line;
}

