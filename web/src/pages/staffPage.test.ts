// 员工页头部的记忆计数必须随记忆变动刷新（review-tw 追加项）。
// 症状：在记忆标签里新增/改/退役一条后，下方用量变成 `1 / 40`，头部仍是 `0 memory entries`；
// 日志里撤销同样不刷新。根因是 `StaffPage` 渲染 `MemoryTab` / `LogTab` 时没传 `onChanged`
// （两个组件的 `onChanged` 那时是可选参数，漏传不会报错）。
//
// 现在两边都把 `onChanged` 声明成必填，TypeScript 就能挡住漏传；这个文件再守住
// 「传的是页面重载函数」这一步，避免有人填个空箭头让它编译通过。
// 仓库没有 DOM 测试环境（PLAN §2 不为测试引入 jsdom），所以断言源码里的接法。

import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { test } from "node:test";

const read = (path: string) => readFileSync(new URL(path, import.meta.url), "utf8");

const staffPage = read("./StaffPage.tsx");
const memoryTab = read("./MemoryTab.tsx");
const logTab = read("./LogTab.tsx");

function propsOf(source: string, tag: string): string {
  const match = new RegExp(`<${tag}\\s[^>]*>`, "u").exec(source);
  assert.ok(match !== null, `找不到 <${tag} …>，请同步更新这条断言`);
  return match[0];
}

test("StaffPage: 记忆标签把 onChanged 接到 props.onReload", () => {
  assert.match(
    propsOf(staffPage, "MemoryTab"),
    /onChanged=\{props\.onReload\}/u,
    "MemoryTab 的 onChanged 必须接 props.onReload，否则头部计数不刷新",
  );
});

test("StaffPage: 日志标签把 onChanged 接到 props.onReload", () => {
  assert.match(
    propsOf(staffPage, "LogTab"),
    /onChanged=\{props\.onReload\}/u,
    "LogTab 撤销后也要刷新头部计数，onChanged 必须接 props.onReload",
  );
});

test("MemoryTab / LogTab: onChanged 是必填参数", () => {
  for (const [name, source] of [
    ["MemoryTab", memoryTab],
    ["LogTab", logTab],
  ] as const) {
    assert.match(
      source,
      /\n  onChanged: \(\) => void;/u,
      `${name} 的 onChanged 必须必填（不能写 ?:），漏传才编译报错`,
    );
  }
});
