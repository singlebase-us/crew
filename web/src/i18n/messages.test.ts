// messages.ts 的单元测试：网页词典与查词。
// 跑法：make web-test（node --experimental-strip-types --test 'web/src/**/*.test.ts'）。

import assert from "node:assert/strict";
import { test } from "node:test";
import { DOCUMENT_TITLE, translate } from "./messages.ts";

test("translate: 各语言的标题都有值且互不相同（托盘靠它触发）", () => {
  const zh = translate("zh-CN", DOCUMENT_TITLE);
  const en = translate("en", DOCUMENT_TITLE);
  assert.ok(zh.length > 0);
  assert.ok(en.length > 0);
  assert.notEqual(zh, en);
});

test("translate: 中文词典缺的句子显示英文原句", () => {
  assert.equal(translate("zh-CN", "No such sentence {x}", { x: 1 }), "No such sentence 1");
  assert.equal(translate("zh-CN", "Cancel"), "取消");
  assert.equal(translate("en", "Cancel"), "Cancel");
});
