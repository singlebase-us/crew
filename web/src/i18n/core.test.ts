// core.ts 的单元测试（proposal §5.2 W0 的验收：detect 的优先级、复数、缺参数、回退）。
// 跑法：make web-test（node --experimental-strip-types --test 'web/src/**/*.test.ts'）。

import assert from "node:assert/strict";
import { test } from "node:test";
import {
  DEFAULT_LANG,
  detect,
  fillText,
  fmtDateTime,
  langFromTag,
  pickMessage,
  readCookie,
  selectPlural,
  translate,
} from "./core.ts";
import type { Lang, Message } from "./core";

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

test("selectPlural: 英文按 n 选 one / other", () => {
  const forms = { one: "{n} item", other: "{n} items" };
  assert.equal(selectPlural(forms, "en", 1), "{n} item");
  assert.equal(selectPlural(forms, "en", 2), "{n} items");
  assert.equal(selectPlural(forms, "en", 0), "{n} items");
});

test("selectPlural: 中文只写 other，任何 n 都用它", () => {
  const forms = { other: "{n} 条" };
  assert.equal(selectPlural(forms, "zh-CN", 1), "{n} 条");
  assert.equal(selectPlural(forms, "zh-CN", 7), "{n} 条");
});

test("selectPlural: 没传 n 或 n 不是数就用 other，不抛错", () => {
  const forms = { one: "one", other: "other" };
  assert.equal(selectPlural(forms, "en", undefined), "other");
  assert.equal(selectPlural(forms, "en", Number.NaN), "other");
});

test("fillText: 填上参数", () => {
  assert.equal(fillText("已新增记忆 {id}", { id: 7 }), "已新增记忆 7");
  assert.equal(fillText("{a}{b}", { a: "x", b: "y" }), "xy");
});

test("fillText: 缺参数时原样留着占位符", () => {
  assert.equal(fillText("{a} / {b}", { a: "x" }), "x / {b}");
  assert.equal(fillText("{a}"), "{a}");
});

test("pickMessage: 当前语言缺 key 时回退到中文", () => {
  const dicts: Record<Lang, Record<string, Message>> = {
    "zh-CN": { "area.key": "中文值" },
    en: {},
  };
  assert.equal(pickMessage(dicts, "en", "area.key"), "中文值");
  assert.equal(pickMessage(dicts, "en", "area.missing"), undefined);
});

test("translate: 各语言的标题都有值且互不相同（托盘靠它触发）", () => {
  const zh = translate("zh-CN", "shell.document_title");
  const en = translate("en", "shell.document_title");
  assert.ok(zh.length > 0);
  assert.ok(en.length > 0);
  assert.notEqual(zh, en);
});

test("fmtDateTime: 两种语言都能格式化，输出跟着语言走", () => {
  const ms = Date.UTC(2026, 0, 2, 3, 4, 5);
  const en = fmtDateTime("en", ms);
  const zh = fmtDateTime("zh-CN", ms);
  assert.match(en, /2026/);
  assert.match(zh, /2026/);
  assert.notEqual(en, zh);
});
