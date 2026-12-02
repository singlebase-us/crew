// 停放的标签页里的终端退出（§4.26 交互模型 v2 X4）：只靠轮询发现，判定是纯函数。

import assert from "node:assert/strict";
import { test } from "node:test";
import type { InstanceGroup, Instances } from "../api/types.ts";
import { afterPoll, NOTHING_SEEN } from "./gone.ts";

const parent = (address: string, present: boolean | null = true) => ({
  address,
  name: address,
  agent: "pi",
  status: "idle",
  state: "idle",
  where: "",
  present,
});

/** `shells` 为 `null` = 服务端这一组读不到（`hc ls --label crew.shell=1` 失败），`"absent"` = WB1 之前的 serve 没有这个键。 */
const poll = (terminals: string[], tree: InstanceGroup[] = [], shells: string[] | null | "absent" = []): Instances => ({
  terminals: terminals.map((address) => ({ address })),
  tree,
  ...(shells === "absent" ? {} : { shells: shells === null ? null : shells.map((address) => ({ address, name: `shell-${address}` })) }),
});

test("an address listed before and missing from a successful poll is gone", () => {
  const first = afterPoll(NOTHING_SEEN, poll(["t1", "t2"], [], ["s9"]));
  assert.deepEqual(first.gone, []);
  const second = afterPoll(first.seen, poll(["t2"]));
  assert.deepEqual(second.gone, ["t1", "s9"]);
  // 已经算过一次的不再算第二次。
  assert.deepEqual(afterPoll(second.seen, poll(["t2"])).gone, []);
});

test("a failed poll ends nothing", () => {
  const first = afterPoll(NOTHING_SEEN, poll(["t1", "t2"]));
  const failed = afterPoll(first.seen, null);
  assert.deepEqual(failed.gone, []);
  assert.equal(failed.seen, first.seen);
  // 失败之后下一次成功的轮询仍然拿失败之前的列表比。
  assert.deepEqual(afterPoll(failed.seen, poll(["t2"])).gone, ["t1"]);
});

test("a shell opened from the page is not gone before it was ever listed", () => {
  // 网页刚开出 s9，`/api/instances` 还没赶上：两次轮询都不列它，它不算没了。
  const first = afterPoll(NOTHING_SEEN, poll(["t1"]));
  const second = afterPoll(first.seen, poll(["t1"]));
  assert.deepEqual(second.gone, []);
  assert.ok(!second.seen.all.has("s9"));
  // 列出来以后再消失才算。
  const listed = afterPoll(second.seen, poll(["t1"], [], ["s9"]));
  assert.deepEqual(afterPoll(listed.seen, poll(["t1"])).gone, ["s9"]);
});

test("a commander group head that moves to another group is not gone", () => {
  // 第一次：c1 是自己那一组的组头（上级）；第二次：c1 挪进了 c0 那一组，成了树节点。
  const before = poll([], [{ parent: parent("c1"), children: [{ address: "t5", children: [] }] }]);
  const after = poll([], [
    { parent: parent("c0"), children: [{ address: "c1", children: [{ address: "t5", children: [] }] }] },
  ]);
  const first = afterPoll(NOTHING_SEEN, before);
  assert.deepEqual(afterPoll(first.seen, after).gone, []);
});

test("a group head whose own terminal is gone counts as not listed", () => {
  // 父终端退出了、下级还在：组照旧列着，但 `present: false`。
  const first = afterPoll(NOTHING_SEEN, poll([], [{ parent: parent("c1"), children: [{ address: "t5", children: [] }] }]));
  const second = afterPoll(first.seen, poll([], [{ parent: parent("c1", false), children: [{ address: "t5", children: [] }] }]));
  assert.deepEqual(second.gone, ["c1"]);
  // 全量列表拿不到（`null`）时不知道，照列出算。
  const unknown = afterPoll(first.seen, poll([], [{ parent: parent("c1", null), children: [{ address: "t5", children: [] }] }]));
  assert.deepEqual(unknown.gone, []);
});

test("an unreadable shell list keeps the shells it listed before instead of counting them as gone", () => {
  // 评审 P1：`shells: null` 是「这一组读不到」，不是「一个 shell 都没有」；当成空会把所有 shell 格静默删掉。
  const first = afterPoll(NOTHING_SEEN, poll(["t1"], [], ["s9", "s8"]));
  const unreadable = afterPoll(first.seen, poll(["t1"], [], null));
  assert.deepEqual(unreadable.gone, []);
  // 读不到持续好几次也一样；实例那一半照常判定。
  const again = afterPoll(unreadable.seen, poll([], [], null));
  assert.deepEqual(again.gone, ["t1"]);
  // 再读得到时，按读到的列表判定：s8 不在了才算没了。
  const readable = afterPoll(again.seen, poll([], [], ["s9"]));
  assert.deepEqual(readable.gone, ["s8"]);
  // 没有 `shells` 键（WB1 之前的 serve）同样是「不知道」。
  const old = afterPoll(first.seen, poll(["t1"], [], "absent"));
  assert.deepEqual(old.gone, []);
});
