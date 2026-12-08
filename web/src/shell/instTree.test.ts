// 在岗实例树的小算法：结束失败的提示。

import assert from "node:assert/strict";
import { test } from "node:test";
import { stopFailure } from "./instTree.ts";

test("结束失败的提示带上服务端 message，没有 hint 时不加空括号", () => {
  assert.deepEqual(stopFailure({ message: "gone", hint: "run crew staff" }), {
    msg: "Could not end the terminal: {message} (hint: {hint})",
    params: { message: "gone", hint: "run crew staff" },
  });
  assert.deepEqual(stopFailure({ message: "gone", hint: "" }), {
    msg: "Could not end the terminal: {message}",
    params: { message: "gone" },
  });
});
