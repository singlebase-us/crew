// rename.ts 的单元测试（PLAN §4.8 验收；`crew.alias` 显示名）。

import assert from "node:assert/strict";
import { test } from "node:test";
import { ALIAS_MAX, aliasChange, aliasDraft, aliasFailure } from "./alias.ts";

test("aliasDraft trims the name and treats a blank box as clearing it", () => {
  assert.equal(aliasDraft("  构建日志  "), "构建日志");
  assert.equal(aliasDraft("构建 日志"), "构建 日志", "中间的空白保留");
  for (const blank of ["", "   ", "\t\n"]) assert.equal(aliasDraft(blank), null, "清空就是恢复默认");
});

test("aliasDraft keeps the name within the limit the server enforces", () => {
  assert.equal(ALIAS_MAX, 40);
  const longest = "名".repeat(ALIAS_MAX);
  assert.equal(aliasDraft(longest), longest, "刚好 40 个字符的名字照收");
});

test("aliasChange keeps a box that was opened and left alone from writing anything", () => {
  // 评审 R-2：打开改名框、什么都没改就回车或点别处，等于取消——尤其不能把实例名写进 `crew.alias`。
  assert.deepEqual(aliasChange(null, ""), { kind: "keep" }, "空框、本来没名字");
  assert.deepEqual(aliasChange(null, "   "), { kind: "keep" }, "只有空白也一样");
  assert.deepEqual(aliasChange("构建日志", "构建日志"), { kind: "keep" }, "已经有了的显示名原样不动");
  assert.deepEqual(aliasChange("构建日志", "  构建日志 "), { kind: "keep" }, "只改了首尾空白也算没改");
});

test("aliasChange writes a new name and clears only an existing one", () => {
  assert.deepEqual(aliasChange(null, "构建日志"), { kind: "write", alias: "构建日志" });
  assert.deepEqual(aliasChange("构建日志", "构建日志 v2"), { kind: "write", alias: "构建日志 v2" });
  assert.deepEqual(aliasChange("构建日志", "  "), { kind: "write", alias: null }, "清空才删 label");
});

test("aliasFailure puts the hint in parentheses only when the server gives one", () => {
  assert.deepEqual(aliasFailure({ message: "hc label failed", hint: "" }), {
    msg: "Could not rename the instance: {message}",
    params: { message: "hc label failed" },
  });
  assert.deepEqual(aliasFailure({ message: "the name is too long", hint: "use 40 characters or fewer" }), {
    msg: "Could not rename the instance: {message} (hint: {hint})",
    params: { message: "the name is too long", hint: "use 40 characters or fewer" },
  });
});
