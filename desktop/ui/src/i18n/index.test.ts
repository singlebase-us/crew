// 选择页 i18n 的单元测试：语言优先级与交给外壳的托盘表（proposal §3.3.1）。
// 跑法：make web-test（node --experimental-strip-types --test 'desktop/ui/src/**/*.test.ts'）。

import assert from "node:assert/strict";
import { test } from "node:test";
import { chooserLang, trayTable } from "./index.ts";
import type { Dicts } from "./index.ts";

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

test("trayTable: 缺任一项的语言不出现，不走回退链", () => {
  const dicts: Dicts = {
    "zh-CN": { "tray.choose_label": "切换运行位置", "tray.quit_label": "退出" },
    en: { "tray.choose_label": "Switch location" },
  };
  // 若走 pickMessage 回退，en 会拿到中文「退出」；这里必须整条缺席，外壳用内置英文。
  assert.deepEqual(trayTable(dicts), { "zh-CN": { choose: "切换运行位置", quit: "退出" } });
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
    assert.deepEqual(Object.keys(entry).sort(), ["choose", "quit"]);
    for (const text of [entry.choose, entry.quit]) {
      const chars = [...text].length;
      assert.ok(chars >= 1 && chars <= 40, `${lang}: ${JSON.stringify(text)} 有 ${chars} 个字符`);
      assert.doesNotMatch(text, /\p{Cc}/u);
    }
  }
});
