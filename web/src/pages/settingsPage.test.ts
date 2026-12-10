// 设置页与它的入口（任务 #221 第 1 条）。
//
// 仓库没有 DOM 测试环境（PLAN §2 不为测试引入 jsdom），这里断言源码：
// 顶栏的稳定句柄还在、`#settings` 有路由、设置页只读。WK3 起设置、协作图、lint、帮助四个按钮抽到了
// `shell/NavButtons.tsx`，只挂在左栏底部（`shell/AsideFoot.tsx`）；用户 2026-12-01 定的：左栏收起时
// 图标行跟着收起，不挪到顶栏。所以顶栏只剩展开按钮、标签、右侧侧栏的展开按钮；「招聘」（`#hire`）用户
// 2026-12-09 要求收进左栏，在「员工档案」一节的标题行（`shell/StaffList.tsx`）。

import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { test } from "node:test";

const read = (path: string) => readFileSync(new URL(path, import.meta.url), "utf8");

const topbar = read("../shell/Topbar.tsx");
const nav = read("../shell/NavButtons.tsx");
const asideFoot = read("../shell/AsideFoot.tsx");
const sheetBar = read("../workspace/view/SheetBar.tsx");
const staffList = read("../shell/StaffList.tsx");
/** 顶栏这一带：顶栏 + 左栏底部（四个次要按钮在后者里）+ 员工档案节标题（招聘按钮在那里）。 */
const chrome = [topbar, nav, asideFoot, sheetBar, staffList].join("\n");
const hooks = read("../hooks.ts");
const settings = read("./SettingsPage.tsx");

test("顶栏的稳定句柄都还在（verify-crew 靠它们）", () => {
  for (const id of ["settings", "hire", "help", "lint-badge", "flow-link", "aside-toggle", "new-tab", "rail-toggle"]) {
    assert.match(chrome, new RegExp(`id="${id}"`, "u"), `顶栏这一带少了 #${id}`);
  }
  // 四个次要按钮只挂在 `NavButtons` 里一份：两处各写一份的话 id 会重复、文案会对不上。
  for (const id of ["settings", "flow-link", "lint-badge", "help"]) {
    assert.equal(nav.split(`id="${id}"`).length, 2, `#${id} 应该只在 NavButtons 里出现一次`);
    assert.equal(topbar.includes(`id="${id}"`), false, `顶栏不该自己再写 #${id}`);
    assert.equal(asideFoot.includes(`id="${id}"`), false, `左栏底部不该自己再写 #${id}`);
  }
});

test("界面语言和主题只在设置页里改，顶栏没有它们的按钮", () => {
  for (const id of ["lang", "theme"]) {
    assert.doesNotMatch(chrome, new RegExp(`id="${id}"`, "u"), `顶栏这一带不该再有 #${id}`);
  }
  assert.equal(chrome.includes("setLang"), false, "顶栏这一带不该切语言");
  assert.match(settings, /name="crew-language"/u);
  assert.match(settings, /name="crew-theme"/u);
});

test("顶栏的设置按钮与 #settings 路由接上", () => {
  assert.match(nav, /id="settings"/u);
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

test("招聘按钮在左栏「员工档案」节标题里，不在顶栏（用户 2026-12-09）", () => {
  assert.equal(topbar.includes('id="hire"'), false, "顶栏不该再有 #hire");
  assert.equal(staffList.split('id="hire"').length, 2, "#hire 应该只在 StaffList 的节标题里出现一次");
});

test("the shortcuts section is a disclosure that opens from #settings/keys and from Customize", () => {
  const keys = read("./KeysSection.tsx");
  const app = read("../App.tsx");
  // 折叠按钮带 aria-expanded / aria-controls 与 data-state；内容只在展开时画。
  assert.match(keys, /id="keys-toggle"[\s\S]*aria-expanded=\{open\}[\s\S]*aria-controls=\{bodyId\}[\s\S]*data-state=\{open \? "open" : "closed"\}/u);
  assert.match(keys, /<div id=\{bodyId\} className="keys-body" hidden=\{!open\}>\s*\{open \? \(/u);
  // 直达与帮助弹层的「Customize…」都展开再聚焦折叠按钮。
  assert.match(keys, /if \(!focus\) return;\s*keysSectionOpen\.set\(true\);/u);
  assert.match(app, /keysSectionOpen\.set\(true\);\s*const head = document\.querySelector<HTMLElement>\("#keys-toggle"\);/u);
  // 搜索框在折叠区外，有字时展开。
  assert.ok(keys.indexOf('id="keys-search"') < keys.indexOf('className="keys-body"'));
  assert.match(keys, /keysSectionOpen\.set\(openAfterSearch\(/u);
});
