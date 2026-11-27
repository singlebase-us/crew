// 选择页 i18n 的单元测试：语言优先级与交给外壳的托盘表（proposal §3.3.1）。
// 跑法：make web-test（node --experimental-strip-types --test 'desktop/ui/src/**/*.test.ts'）。

import assert from "node:assert/strict";
import { test } from "node:test";
import { chooserLang, makeI18n, trayTable } from "./index.ts";

test("chooserLang: ui_lang 优先于 navigator.languages", () => {
  assert.equal(chooserLang("zh-CN", ["en-US"]), "zh-CN");
  assert.equal(chooserLang("en", ["zh-CN", "zh"]), "en");
});

test("chooserLang: ui_lang 为空或不认识时回落到 navigator，再回落到英文", () => {
  assert.equal(chooserLang(null, ["zh-CN"]), "zh-CN");
  assert.equal(chooserLang("fr", ["zh-CN"]), "zh-CN");
  assert.equal(chooserLang("zh-TW;x", ["en-GB"]), "en");
  assert.equal(chooserLang(null, []), "en");
});

test("trayTable: 中文缺任一项时整条缺席，不拼半中半英", () => {
  const en = { open: "Open window", choose: "Switch location", quit: "Quit" };
  assert.deepEqual(trayTable({ "Switch location": "切换运行位置" }), { en });
  assert.deepEqual(trayTable({ "Switch location": "切换运行位置", Quit: "退出" }), { en });
  assert.deepEqual(trayTable({ "Open window": "打开窗口", "Switch location": "切换运行位置", Quit: "退出" }), {
    en,
    "zh-CN": { open: "打开窗口", choose: "切换运行位置", quit: "退出" },
  });
});

test("makeI18n: 中文查词典，缺的显示英文原句；rich 把占位符换成节点", () => {
  assert.equal(makeI18n("zh-CN").t("Start"), "启动");
  assert.equal(makeI18n("zh-CN").t("Not in the dictionary {x}", { x: 1 }), "Not in the dictionary 1");
  assert.equal(makeI18n("en").t("Start"), "Start");
  const parts = makeI18n("en").rich("Choose where {cmd} runs.", { cmd: "CMD" });
  assert.equal(parts.length, 3);
  assert.equal(parts[0], "Choose where ");
  assert.equal(parts[2], " runs.");
});

// 与 desktop/src/tray.rs 的 validate 同口径：1–8 种语言，语言名 2–16 个 [A-Za-z0-9-]，
// 每条 1–40 个字符、不含控制字符。
test("trayTable: 真实词典的输出满足外壳 validate 的约束", () => {
  const table = trayTable();
  const langs = Object.keys(table);
  assert.ok(langs.length >= 1 && langs.length <= 8, `语言数 ${langs.length}`);
  assert.deepEqual(langs.sort(), ["en", "zh-CN"]);
  for (const [lang, entry] of Object.entries(table)) {
    assert.match(lang, /^[A-Za-z0-9-]{2,16}$/);
    assert.deepEqual(Object.keys(entry).sort(), ["choose", "open", "quit"]);
    for (const text of [entry.open, entry.choose, entry.quit]) {
      const chars = [...text].length;
      assert.ok(chars >= 1 && chars <= 40, `${lang}: ${JSON.stringify(text)} 有 ${chars} 个字符`);
      assert.doesNotMatch(text, /\p{Cc}/u);
    }
  }
});
