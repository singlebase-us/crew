// 左栏行顺序：cookie 编解码、与在场项合并、移动一项、在岗树按组记。

import assert from "node:assert/strict";
import { test } from "node:test";
import {
  ORDER_MAX,
  arrange,
  dropFromOrder,
  groupKey,
  itemKey,
  moveRelative,
  parseGroups,
  parseOrder,
  serializeGroups,
  serializeOrder,
} from "./rowOrder.ts";

test("顺序表与 cookie 值互转，名字里的分隔符被转义", () => {
  const names = ["alice", "bob-x", "名字 with space", "a~b|c"];
  const raw = serializeOrder(names);
  assert.notEqual(raw, null);
  assert.deepEqual(parseOrder(raw), names);
  // 名字里的分隔符必须被转义：按分隔符切回来正好是 4 段，否则名字里的 , 会被当成两条。
  assert.equal((raw ?? "").split(",").length, names.length);
});

test("坏掉的转义、空条目、重复项都丢掉", () => {
  assert.deepEqual(parseOrder("alice,%E0%A4%A,alice,,bob"), ["alice", "bob"]);
  assert.deepEqual(parseOrder(null), []);
  assert.equal(serializeOrder([]), null);
});

test("超过上限时从尾部截掉，仍然读得回来", () => {
  const names = Array.from({ length: 400 }, (_, i) => `instance-${i}-crew-rs`);
  const raw = serializeOrder(names, 200);
  assert.notEqual(raw, null);
  assert.ok((raw ?? "").length <= 200);
  const back = parseOrder(raw);
  assert.ok(back.length > 0 && back.length < names.length);
  // 留下的是靠前的那些，顺序不变。
  assert.deepEqual(back, names.slice(0, back.length));
});

test("按记录的顺序排，新项按默认顺序排后面，失效的项丢掉", () => {
  assert.deepEqual(arrange(["b", "gone", "a"], ["a", "b", "c", "d"]), ["b", "a", "c", "d"]);
  assert.deepEqual(arrange([], ["a", "b"]), ["a", "b"]);
});

test("把一项挪到另一项前后，落点不在列表里就不动", () => {
  const present = ["a", "b", "c"];
  assert.deepEqual(moveRelative([], present, "c", "a", false), ["c", "a", "b"]);
  assert.deepEqual(moveRelative([], present, "a", "c", true), ["b", "c", "a"]);
  assert.deepEqual(moveRelative([], present, "a", "a", true), present);
  assert.deepEqual(moveRelative([], present, "a", "nope", false), present);
});

test("记录里删掉一项，其余顺序不变；再写回时 cookie 里没有它", () => {
  assert.deepEqual(dropFromOrder(["b", "a", "c"], "a"), ["b", "c"]);
  assert.deepEqual(dropFromOrder(["b", "a"], "nope"), ["b", "a"]);
  assert.equal(serializeOrder(dropFromOrder(["b", "a", "c"], "a")), "b,c");
});

test("在岗树的键：有名字用名字，没有用地址", () => {
  assert.equal(itemKey({ name: "alice-crew-rs", address: "t14m" }), "alice-crew-rs");
  assert.equal(itemKey({ name: null, address: "t14m" }), "t14m");
  assert.equal(itemKey({ address: "t14m" }), "t14m");
  assert.equal(groupKey({ name: "commander", address: "t12j" }), "commander");
  assert.equal(groupKey({ name: null, address: "t12j" }), "t12j");
  assert.equal(groupKey(null), "-");
});

test("每组一份顺序：组名和条目各自转义，互不串组", () => {
  const groups = new Map([
    ["commander", ["alice-crew-rs", "bob-crew-rs"]],
    ["t12j", ["carol-crew-rs"]],
  ]);
  const raw = serializeGroups(groups);
  const back = parseGroups(raw);
  assert.deepEqual(back.get("commander"), ["alice-crew-rs", "bob-crew-rs"]);
  assert.deepEqual(back.get("t12j"), ["carol-crew-rs"]);
  assert.deepEqual(parseGroups(null), new Map());
  assert.equal(serializeGroups(new Map()), null);
});

test("在岗树的 cookie 超长时整组丢掉，不会写出半组", () => {
  const groups = new Map(
    Array.from({ length: 40 }, (_, i) => [`parent-${i}`, [`instance-${i}-crew-rs`, `other-${i}-crew-rs`]]),
  );
  const raw = serializeGroups(groups, 200);
  assert.ok((raw ?? "").length <= 200);
  const back = parseGroups(raw);
  assert.ok(back.size > 0 && back.size < groups.size);
  for (const [group, items] of back) {
    assert.deepEqual(items, groups.get(group));
  }
  assert.ok(ORDER_MAX >= 200);
});
