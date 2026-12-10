// label.ts 的单元测试（PLAN §4.16 验收；DESIGN 第 24 条）。

import assert from "node:assert/strict";
import { test } from "node:test";
import { primary, secondary, spoken, suffix } from "./label.ts";
import type { FlowNode } from "./model.ts";

function node(over: Partial<FlowNode>): FlowNode {
  return {
    address: "t1hf", kind: "staff", parent: "t12j", present: true, cycle: false, name: "senior-fe-term-view", alias: null,
    where: "crew-rs / 3", agent: "pi", state: "live", status: "working", rawStatus: "working",
    staff: "senior-fe", title: "高级前端工程师", model: "claude-opus-5-5", lit: true, reportSource: "label", doing: null, shown: "working", work: null, waiting: false, stateName: null, stateLabel: null, ...over,
  };
}

test("a staff node leads with the title and puts the staff name on the second line", () => {
  const n = node({});
  assert.equal(primary(n), "高级前端工程师");
  assert.equal(suffix(n), "term-view");
  assert.equal(secondary(n), "senior-fe");
  assert.equal(spoken(n), "高级前端工程师 (term-view)");
});

test("without a title the staff name moves up and is not repeated below", () => {
  const n = node({ title: null });
  assert.equal(primary(n), "senior-fe");
  assert.equal(suffix(n), "term-view");
  assert.equal(secondary(n), "");
});

test("a staff node with no label falls back to the instance name", () => {
  const n = node({ title: null, staff: null });
  assert.equal(primary(n), "senior-fe-term-view");
  assert.equal(suffix(n), "");
  assert.equal(secondary(n), "");
});

test("a nameless root shows the staff behind the label, title first", () => {
  // 前台 `crew run fe-dev` 在 Commander 的终端里：终端没有名字，label 补出员工和 title。
  const n = node({ kind: "root", address: "t12j", parent: null, name: null, staff: "senior-fe", title: "高级前端工程师", where: "crew-rs / Leader" });
  assert.equal(primary(n), "高级前端工程师");
  assert.equal(suffix(n), "");
  assert.equal(secondary(n), "senior-fe");
  assert.equal(spoken(n), "高级前端工程师");
});

test("a nameless root without a title leads with the staff name and keeps where", () => {
  const n = node({ kind: "root", address: "t12j", parent: null, name: null, staff: "senior-fe", title: null, where: "crew-rs / Leader" });
  assert.equal(primary(n), "senior-fe");
  assert.equal(secondary(n), "crew-rs / Leader");
});

test("a root node shows the terminal name and where, never a title", () => {
  const n = node({ kind: "root", address: "t12j", parent: null, name: "commander", staff: null, title: null, model: null });
  assert.equal(primary(n), "commander");
  assert.equal(suffix(n), "");
  assert.equal(secondary(n), "crew-rs / 3");
});

test("node text never contains the address, even when nothing else is known", () => {
  const gone = node({ kind: "root", address: "t9zz", name: null, where: null, staff: null, title: null, present: false });
  const bare = node({ address: "t9zz", name: null, staff: null, title: null });
  for (const n of [node({}), node({ title: null }), gone, bare]) {
    const text = [primary(n), suffix(n), secondary(n), spoken(n)].join("|");
    assert.equal(text.includes(n.address), false, text);
  }
  assert.equal(primary(gone), null);
  assert.equal(primary(bare), null);
  assert.equal(spoken(bare), null);
});
