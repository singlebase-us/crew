// 选择页与外壳约定的纯函数单测。跑法：make web-test。

import assert from "node:assert/strict";
import { test } from "node:test";
import { themeOf } from "./tauri.ts";

test("themeOf keeps dark and light and treats anything else as following the system", () => {
  assert.equal(themeOf("dark"), "dark");
  assert.equal(themeOf("light"), "light");
  assert.equal(themeOf(null), null);
  assert.equal(themeOf("system"), null);
});
