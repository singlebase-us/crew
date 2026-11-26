// core.ts 的单元测试（proposal §5.2 W0 的验收：detect 的优先级、复数、缺参数、缺词回退英文）。
// 跑法：make web-test（node --experimental-strip-types --test 'web/src/**/*.test.ts'）。

import assert from "node:assert/strict";
import { test } from "node:test";
import {
  DEFAULT_LANG,
  detect,
  fillText,
  fmtDateTime,
  langFromTag,
  localize,
  readCookie,
  selectPlural,
} from "./core.ts";

test("detect: cookie 优先于 navigator", () => {
  assert.equal(detect({ cookie: "crew-lang=en", languages: ["zh-CN"] }), "en");
  assert.equal(detect({ cookie: "crew-lang=zh-CN", languages: ["en-US"] }), "zh-CN");
});

test("detect: cookie 的值不认识或为空时退回 navigator", () => {
  assert.equal(detect({ cookie: "crew-lang=fr", languages: ["zh-TW"] }), "zh-CN");
  assert.equal(detect({ cookie: "crew-lang=", languages: ["en-GB"] }), "en");
});

test("detect: cookie 名字要精确匹配", () => {
  assert.equal(detect({ cookie: "crew-langx=en; a=1", languages: ["zh-CN"] }), "zh-CN");
});

test("detect: navigator 的 zh 与 zh-TW 都映射到 zh-CN", () => {
  assert.equal(detect({ languages: ["zh"] }), "zh-CN");
  assert.equal(detect({ languages: ["zh-TW"] }), "zh-CN");
  assert.equal(detect({ languages: ["zh-Hant-HK", "en"] }), "zh-CN");
});

test("detect: navigator 的 en-GB 映射到 en", () => {
  assert.equal(detect({ languages: ["en-GB"] }), "en");
});

test("detect: 认不出的语言跳过，接着看下一个", () => {
  assert.equal(detect({ languages: ["fr-FR", "en"] }), "en");
  assert.equal(detect({ languages: ["fr-FR"] }), DEFAULT_LANG);
});

test("detect: 什么线索都没有时用英文（Q4）", () => {
  assert.equal(detect(), "en");
  assert.equal(detect({}), "en");
  assert.equal(detect({ cookie: "a=1", languages: [] }), "en");
});

test("readCookie: 按名字取值，忽略别的 cookie 与空格", () => {
  assert.equal(readCookie("a=1; crew-lang=en; b=2", "crew-lang"), "en");
  assert.equal(readCookie("crew-lang = zh-CN", "crew-lang"), "zh-CN");
  assert.equal(readCookie("", "crew-lang"), null);
  assert.equal(readCookie("a=1", "crew-lang"), null);
});

test("langFromTag: 大小写不敏感，其余返回 null", () => {
  assert.equal(langFromTag("ZH-Hans"), "zh-CN");
  assert.equal(langFromTag("EN_us"), "en");
  assert.equal(langFromTag("fr"), null);
});

test("selectPlural: 英文按 n 选单复数", () => {
  const msg = ["{n} item", "{n} items"] as const;
  assert.equal(selectPlural(msg, 1), "{n} item");
  assert.equal(selectPlural(msg, 2), "{n} items");
  assert.equal(selectPlural(msg, 0), "{n} items");
  assert.equal(selectPlural("{n} / {max}", 1), "{n} / {max}");
});

test("selectPlural: 没传 n 或 n 不是数就用复数形，不抛错", () => {
  const msg = ["one", "other"] as const;
  assert.equal(selectPlural(msg, undefined), "other");
  assert.equal(selectPlural(msg, Number.NaN), "other");
});

test("fillText: 填上参数", () => {
  assert.equal(fillText("已新增记忆 {id}", { id: 7 }), "已新增记忆 7");
  assert.equal(fillText("{a}{b}", { a: "x", b: "y" }), "xy");
});

test("fillText: 缺参数时原样留着占位符", () => {
  assert.equal(fillText("{a} / {b}", { a: "x" }), "x / {b}");
  assert.equal(fillText("{a}"), "{a}");
});

test("localize: 中文查词典（复数按第二项），缺的显示英文；英文界面不查词典", () => {
  const dict = { "{n} items": "{n} 条", Save: "保存" };
  assert.equal(localize(dict, "zh-CN", ["{n} item", "{n} items"], { n: 1 }), "1 条");
  assert.equal(localize(dict, "zh-CN", "Save"), "保存");
  assert.equal(localize(dict, "zh-CN", "Missing {x}", { x: "y" }), "Missing y");
  assert.equal(localize(dict, "en", ["{n} item", "{n} items"], { n: 1 }), "1 item");
  assert.equal(localize(dict, "en", "Save"), "Save");
});

test("fmtDateTime: 两种语言都能格式化，输出跟着语言走", () => {
  const ms = Date.UTC(2026, 0, 2, 3, 4, 5);
  const en = fmtDateTime("en", ms);
  const zh = fmtDateTime("zh-CN", ms);
  assert.match(en, /2026/);
  assert.match(zh, /2026/);
  assert.notEqual(en, zh);
});
