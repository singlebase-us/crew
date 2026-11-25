// messages.ts 的单元测试：网页词典与查词。
// 跑法：make web-test（node --experimental-strip-types --test 'web/src/**/*.test.ts'）。

import assert from "node:assert/strict";
import { test } from "node:test";
import { translate } from "./messages.ts";

test("translate: 各语言的标题都有值且互不相同（托盘靠它触发）", () => {
  const zh = translate("zh-CN", "shell.document_title");
  const en = translate("en", "shell.document_title");
  assert.ok(zh.length > 0);
  assert.ok(en.length > 0);
  assert.notEqual(zh, en);
});
