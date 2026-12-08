// 左栏行顺序：cookie 编解码、与在场项合并、移动一项、在岗树按组记。

import assert from "node:assert/strict";
import { test } from "node:test";
import {
  ORDER_MAX,
  ROOT_ORDER_KEY,
  arrange,
  arrangeByKey,
  dropFromOrder,
  groupKey,
  itemKey,
  moveInGroups,
  moveRelative,
  parseGroups,
  parseOrder,
  serializeGroups,
  serializeOrder,
  stableGroupKey,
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

test("顶层组的顺序和组内顺序共用一份记录，保留键与上级组键互不串", () => {
  const groups = new Map([
    [ROOT_ORDER_KEY, ["commander", "t12j", "gone"]],
    ["commander", ["alice-crew-rs", "bob-crew-rs"]],
    ["t12j", ["carol-crew-rs"]],
  ]);
  const back = parseGroups(serializeGroups(groups));
  assert.deepEqual(back.get(ROOT_ORDER_KEY), ["commander", "t12j", "gone"]);
  assert.deepEqual(back.get("commander"), ["alice-crew-rs", "bob-crew-rs"]);
  assert.deepEqual(back.get("t12j"), ["carol-crew-rs"]);
  // 顶层组那一块不能把同名的上级组当成自己：它们是两条独立的记录。
  const onlyRoot = parseGroups(serializeGroups(new Map([[ROOT_ORDER_KEY, ["commander"]], ["commander", []]])));
  assert.deepEqual([...onlyRoot.keys()], [ROOT_ORDER_KEY]);
});

test("顶层组按记录顺序排，新组保持默认顺序排在后面，消失的组忽略", () => {
  // 项的键是 `groupKey(parent)`：有名字用名字、没有用地址，没有上级的组是 `-`。
  assert.deepEqual(arrange(["commander", "gone", "t12j"], ["t12j", "-", "commander"]), ["commander", "t12j", "-"]);
  assert.deepEqual(arrange([], ["commander", "t12j"]), ["commander", "t12j"]);
});

test("拖动一个组头到另一个组头前后，只在组头这一层调序", () => {
  const roots = ["commander", "t12j", "-"];
  assert.deepEqual(moveRelative([], roots, "-", "commander", false), ["-", "commander", "t12j"]);
  assert.deepEqual(moveRelative(["commander", "t12j"], roots, "commander", "t12j", true), ["t12j", "commander", "-"]);
  // 落点不是组头（例如被拖到别的组里）时顺序不变。
  assert.deepEqual(moveRelative([], roots, "commander", "alice-crew-rs", false), roots);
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

// 评审 2026-12-08 的三个反例：下面三条各自在改坏对应实现时会失败。

test("组头的保留键不会和真的上级组键撞上：没有上级的组是 `-`", () => {
  // 反例三：把 ROOT_ORDER_KEY 改成 "-"，组头的顺序就会和「没有上级的组」的实例顺序写进同一条记录。
  assert.notEqual(ROOT_ORDER_KEY, groupKey(null));
  assert.notEqual(ROOT_ORDER_KEY, groupKey({ name: null, address: null }));
});

test("拖动组内实例时顶层组的顺序原样留着", () => {
  // 反例一：写回时只留 `live`（组键）里的组，`@roots` 就被清掉了，刷新后组头顺序全丢。
  const previous = new Map([
    [ROOT_ORDER_KEY, ["t12j", "commander"]],
    ["commander", ["alice-crew-rs", "bob-crew-rs"]],
    ["t12j", ["carol-crew-rs"]],
    ["gone", ["dave-crew-rs"]],
  ]);
  const next = moveInGroups(previous, "commander", ["bob-crew-rs", "alice-crew-rs"], "bob-crew-rs", "alice-crew-rs", false, [
    "commander",
    "t12j",
  ]);
  assert.deepEqual(next.get(ROOT_ORDER_KEY), ["t12j", "commander"]);
  assert.deepEqual(next.get("commander"), ["bob-crew-rs", "alice-crew-rs"]);
  // 已经不存在的组顺手清掉，其余组的实例顺序不动。
  assert.equal(next.has("gone"), false);
  assert.deepEqual(next.get("t12j"), ["carol-crew-rs"]);
});

test("拖动组头时各组的实例顺序原样留着，嵌套组也是", () => {
  // 反例二：写回时拿组头的键（`present`）去筛组，一次拖组头就把组内顺序全丢了。
  // 嵌套组（有下级的实例自己也是一组，`renderNode` 用 `nodeKey(node)` 当组键）的键不在
  // `present` 里，是这条反例真正会丢的那份记录。
  const previous = new Map([
    [ROOT_ORDER_KEY, ["commander", "t12j"]],
    ["commander", ["alice-crew-rs", "bob-crew-rs"]],
    ["alice-crew-rs", ["nested-1-crew-rs", "nested-2-crew-rs"]],
    ["t12j", ["carol-crew-rs"]],
  ]);
  const roots = ["commander", "t12j"];
  const live = ["commander", "alice-crew-rs", "t12j"];
  const next = moveInGroups(previous, ROOT_ORDER_KEY, roots, "t12j", "commander", false, live);
  assert.deepEqual(next.get(ROOT_ORDER_KEY), ["t12j", "commander"]);
  assert.deepEqual(next.get("commander"), ["alice-crew-rs", "bob-crew-rs"]);
  assert.deepEqual(next.get("alice-crew-rs"), ["nested-1-crew-rs", "nested-2-crew-rs"]);
  assert.deepEqual(next.get("t12j"), ["carol-crew-rs"]);
  // 组头消失（例如上级终端结束）也不该连带清掉别的组：只写这一份记录。
  assert.deepEqual([...next.keys()].sort(), [ROOT_ORDER_KEY, "commander", "alice-crew-rs", "t12j"].sort());
});

test("两个上级同名时按记录排，谁也不会被挤掉", () => {
  // P2-1：`arrange` 只留一个键，直接配 Map 会让后一个同名项整个消失。
  const groups = [
    { key: "commander", id: "t12j" },
    { key: "commander", id: "t99x" },
    { key: "t12j", id: "t50a" },
  ];
  const order = ["t12j", "commander"];
  assert.deepEqual(
    arrangeByKey(order, groups, (group) => group.key).map((group) => group.id),
    ["t50a", "t12j", "t99x"],
  );
  // 没记过的键保持原来的先后排在后面。
  assert.deepEqual(
    arrangeByKey([], groups, (group) => group.key).map((group) => group.id),
    ["t12j", "t99x", "t50a"],
  );
});

test("上级的名字这一轮没读到时沿用上一次的组键，顺序不跳", () => {
  // P2-2：`hc list` 的全量列表某一次失败时，服务端把所有上级的 name 填成 null。
  const seen = new Map([["t12j", "commander"]]);
  assert.equal(stableGroupKey({ name: null, address: "t12j" }, seen), "commander");
  assert.equal(stableGroupKey({ name: "t12j", address: "t12j" }, seen), "t12j");
  assert.equal(stableGroupKey({ name: null, address: "t99x" }, seen), "t99x");
  assert.equal(stableGroupKey(null, seen), "-");
});

test("cookie 超长时先保住组头的顺序", () => {
  // P2-3：`@roots` 写在最后时，超长截断会先把它丢掉。
  const groups = new Map([
    ["parent-0", ["instance-0-crew-rs"]],
    [ROOT_ORDER_KEY, ["commander", "t12j"]],
  ]);
  const raw = serializeGroups(groups, 40);
  const back = parseGroups(raw);
  assert.deepEqual(back.get(ROOT_ORDER_KEY), ["commander", "t12j"]);
  assert.equal(back.has("parent-0"), false);
});
