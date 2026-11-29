// 设置页与它的入口（任务 #221 第 1 条）。
//
// 仓库没有 DOM 测试环境（PLAN §2 不为测试引入 jsdom），这里断言源码：
// 顶栏的稳定句柄还在、`#settings` 有路由、设置页只读。

import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { test } from "node:test";

const read = (path: string) => readFileSync(new URL(path, import.meta.url), "utf8");

const topbar = read("../shell/Topbar.tsx");
const hooks = read("../hooks.ts");
const settings = read("./SettingsPage.tsx");

test("顶栏的稳定句柄都还在（verify-crew 靠它们）", () => {
  for (const id of ["settings", "hire", "help", "lint-badge", "flow-link"]) {
    assert.match(topbar, new RegExp(`id="${id}"`, "u"), `顶栏少了 #${id}`);
  }
});

test("界面语言和主题只在设置页里改，顶栏没有它们的按钮", () => {
  for (const id of ["lang", "theme"]) {
    assert.doesNotMatch(topbar, new RegExp(`id="${id}"`, "u"), `顶栏不该再有 #${id}`);
  }
  assert.equal(topbar.includes("setLang"), false, "顶栏不该切语言");
  assert.match(settings, /name="crew-language"/u);
  assert.match(settings, /name="crew-theme"/u);
});

test("顶栏的设置按钮与 #settings 路由接上", () => {
  assert.match(topbar, /id="settings"/u);
  assert.match(hooks, /if \(raw === "settings"\) return \{ kind: "settings" \};/u);
  assert.match(hooks, /return "#settings";/u);
});

test("设置页读 /api/config，不发写请求", () => {
  assert.match(settings, /api\.config\(/u);
  for (const write of ["method: \"POST\"", "method: \"PUT\"", "method: \"DELETE\"", "ifMatch"]) {
    assert.equal(settings.includes(write), false, `设置页不该出现 ${write}`);
  }
  // 语言写 cookie 由 I18nProvider 负责，页面只调 setLang。
  assert.match(settings, /setLang\("zh-CN"\)/u);
});
