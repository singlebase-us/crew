// 在岗实例树的小算法：折叠计数、组头确认文案、结束失败的提示。

import assert from "node:assert/strict";
import { test } from "node:test";
import type { InstanceNode } from "../api/types.ts";
import { countInstances, groupStopMessage, stopFailure } from "./instTree.ts";

const leaf = (address: string): InstanceNode => ({ address, children: [] });

test("子树里的实例数含每个节点，嵌套也算", () => {
  assert.equal(countInstances([]), 0);
  assert.equal(countInstances([leaf("t1")]), 1);
  assert.equal(
    countInstances([
      { address: "t1", children: [leaf("t2"), { address: "t3", children: [leaf("t4")] }] },
      leaf("t5"),
    ]),
    5,
  );
});

test("组头确认文案：一个实例用单数，多个用 other 形并带上数量", () => {
  const one = groupStopMessage(1);
  assert.equal(Array.isArray(one.msg), true);
  assert.equal(
    Array.isArray(one.msg) ? one.msg[0] : "",
    "hc ends child terminals with their parent, so the staff instance listed under it ends too.",
  );
  const four = groupStopMessage(4);
  assert.equal(Array.isArray(four.msg) ? four.msg[1] : "", "hc ends child terminals with their parent, so the {n} staff instances listed under it end too.");
  assert.deepEqual(four.params, { n: 4 });
});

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
