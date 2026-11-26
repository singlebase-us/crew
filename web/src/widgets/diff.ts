// 409 冲突弹层里的逐行差异（旧实现 web/app.js 的 diffLines / foldContext，
// 行为与 PLAN §4.9 的「查看差异」一致）。

import type { TFn } from "../i18n/I18nProvider";

/** `" "` 相同、`"-"` 只在磁盘版本里有、`"+"` 只在本地版本里有、`"⋯"` 被折起来的相同行。 */
export type DiffRow = [" " | "-" | "+" | "⋯", string];

/** 最长公共子序列逐行比较；行数上限由用户手头的文档决定，编辑器本来就只放得下几千行。 */
export function diffLines(before: string, after: string): DiffRow[] {
  const a = before.split("\n");
  const b = after.split("\n");
  const width = b.length + 1;
  const table = new Uint32Array((a.length + 1) * width);
  const at = (i: number, j: number): number => table[i * width + j] ?? 0;
  for (let i = a.length - 1; i >= 0; i -= 1) {
    for (let j = b.length - 1; j >= 0; j -= 1) {
      table[i * width + j] =
        a[i] === b[j] ? at(i + 1, j + 1) + 1 : Math.max(at(i + 1, j), at(i, j + 1));
    }
  }
  const rows: DiffRow[] = [];
  let i = 0;
  let j = 0;
  while (i < a.length && j < b.length) {
    if (a[i] === b[j]) {
      rows.push([" ", a[i] ?? ""]);
      i += 1;
      j += 1;
    } else if (at(i + 1, j) >= at(i, j + 1)) {
      rows.push(["-", a[i] ?? ""]);
      i += 1;
    } else {
      rows.push(["+", b[j] ?? ""]);
      j += 1;
    }
  }
  while (i < a.length) {
    rows.push(["-", a[i] ?? ""]);
    i += 1;
  }
  while (j < b.length) {
    rows.push(["+", b[j] ?? ""]);
    j += 1;
  }
  return rows;
}

/**
 * 只保留改动行前后各 `context` 行，中间连续的相同行折成一行「省略 N 行相同内容」，
 * 免得几十行相同的档案把差异淹掉。
 */
export function foldContext(rows: DiffRow[], context: number, t: TFn): DiffRow[] {
  const keep: boolean[] = rows.map(() => false);
  rows.forEach((row, index) => {
    if (row[0] === " ") return;
    const from = Math.max(0, index - context);
    const to = Math.min(rows.length - 1, index + context);
    for (let k = from; k <= to; k += 1) keep[k] = true;
  });
  const out: DiffRow[] = [];
  let folded = 0;
  rows.forEach((row, index) => {
    if (keep[index] === true) {
      if (folded > 0) {
        out.push(["⋯", t(["{n} identical line folded", "{n} identical lines folded"], { n: folded })]);
        folded = 0;
      }
      out.push(row);
      return;
    }
    folded += 1;
  });
  if (folded > 0) out.push(["⋯", t(["{n} identical line folded", "{n} identical lines folded"], { n: folded })]);
  return out;
}
