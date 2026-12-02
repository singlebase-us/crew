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

const advancedTab = read("./AdvancedTab.tsx");

const staffPage = read("./StaffPage.tsx");
const memoryTab = read("./MemoryTab.tsx");
const logTab = read("./LogTab.tsx");

function propsOf(source: string, tag: string): string {
  const match = new RegExp(`<${tag}\\s[^>]*>`, "u").exec(source);
  assert.ok(match !== null, `找不到 <${tag} …>，请同步更新这条断言`);
  return match[0];
}

// 交互模型 v2 O2 起每个员工页自己持有详情：`reload` 先重取这一页的详情，再让 App 重取员工列表与 lint。
test("StaffPage: reload 重取这一页的详情，再交给 props.onReload", () => {
  assert.match(staffPage, /const reload = useCallback\(\(\) => \{\s*reloadDetail\(\);\s*onReload\(\);/u);
});

test("StaffPage: 记忆标签把 onChanged 接到 reload", () => {
  assert.match(
    propsOf(staffPage, "MemoryTab"),
    /onChanged=\{reload\}/u,
    "MemoryTab 的 onChanged 必须接 reload，否则头部计数不刷新",
  );
});

test("StaffPage: 日志标签把 onChanged 接到 reload", () => {
  assert.match(
    propsOf(staffPage, "LogTab"),
    /onChanged=\{reload\}/u,
    "LogTab 撤销后也要刷新头部计数，onChanged 必须接 reload",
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

test("StaffPage: 第四个标签是 Advanced，profile.toml 表单常驻", () => {
  assert.match(
    staffPage,
    /\{ key: "advanced", labelKey: "Advanced" \}/u,
    "TABS 里要有 Advanced（任务 #221 第 2 条）",
  );
  // 与档案编辑器同样的做法：常驻 + hidden，切标签不丢未保存内容。
  assert.match(staffPage, /hidden=\{tab !== "advanced"\}/u);
  assert.match(
    propsOf(staffPage, "AdvancedTab"),
    /active=\{props\.visible && tab === "advanced"\}/u,
    "AdvancedTab 要拿到 active（这一页可见且在高级标签上），才知道什么时候第一次取详情",
  );
});

test("StaffPage: 头部的 Edit profile 按钮已去掉，不留第二个入口", () => {
  assert.doesNotMatch(staffPage, /Edit profile|onEditProfile/u);
});

test("AdvancedTab: 保存走 PUT /api/staff/<name> + If-Match", () => {
  assert.match(
    advancedTab,
    /api\.staff\.edit\(name, profileEditBody\(values\), detail\.etag\)/u,
  );
  // 409 只给「重新载入」，不提供覆盖（手写的注释没法保留）。
  assert.match(advancedTab, /err\.conflict/u);
});
