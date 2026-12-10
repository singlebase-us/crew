// 右侧侧栏的宽度与开合（crew-rs#327，ADR 0011 §3.11）。

import assert from "node:assert/strict";
import { test } from "node:test";

import { clampRail, parseRailWidth, RAIL_DEFAULT, RAIL_MIN, railKeyWidth, railMax, railOpenAtStart, railSubject } from "./rail.ts";

test("rail width is clamped to 260 px .. min(720 px, half the viewport)", () => {
  assert.equal(railMax(1920), 720);
  assert.equal(railMax(1000), 500);
  assert.equal(railMax(300), RAIL_MIN);
  assert.equal(clampRail(100, 1920), RAIL_MIN);
  assert.equal(clampRail(900, 1920), 720);
  assert.equal(clampRail(Number.NaN, 1920), RAIL_DEFAULT);
});

test("a stored rail width is read back, bad values fall back to the default", () => {
  assert.equal(parseRailWidth("420"), 420);
  assert.equal(parseRailWidth("10"), RAIL_MIN);
  assert.equal(parseRailWidth(null), RAIL_DEFAULT);
  assert.equal(parseRailWidth("wide"), RAIL_DEFAULT);
});

test("arrow keys on the left edge widen with ArrowLeft and narrow with ArrowRight", () => {
  assert.equal(railKeyWidth("ArrowLeft", false, 360, 1920), 376);
  assert.equal(railKeyWidth("ArrowRight", true, 360, 1920), 296);
  assert.equal(railKeyWidth("Home", false, 360, 1920), RAIL_MIN);
  assert.equal(railKeyWidth("End", false, 360, 1920), 720);
  assert.equal(railKeyWidth("Enter", false, 500, 1920), RAIL_DEFAULT);
  assert.equal(railKeyWidth("a", false, 360, 1920), null);
});

test("the rail starts hidden, even on wide windows, until the user opens it once", () => {
  assert.equal(railOpenAtStart(null), false);
  assert.equal(railOpenAtStart("bad"), false);
  assert.equal(railOpenAtStart("0"), false);
  assert.equal(railOpenAtStart("1"), true);
});

test("the rail sticks to the last focused agent instance and only moves to another agent", () => {
  const agents = new Set(["m2", "m3"]);
  // 启动后还没聚焦过 agent：空。
  assert.equal(railSubject(null, null, agents), null);
  assert.equal(railSubject(null, { kind: "settings" }, agents), null);
  assert.equal(railSubject(null, { kind: "term", address: "s1" }, agents), null);
  // 聚焦 agent：换成它。
  assert.equal(railSubject(null, { kind: "term", address: "m2" }, agents), "m2");
  // 切到没有 agent 的内容：粘住上一个。
  for (const focused of [{ kind: "term", address: "s1" }, { kind: "settings" }, { kind: "staff" }, { kind: "flow" }, { kind: "changes", address: "m3" }, null]) {
    assert.equal(railSubject("m2", focused, agents), "m2", JSON.stringify(focused));
  }
  // 从一个 agent 切到另一个 agent：换。
  assert.equal(railSubject("m2", { kind: "term", address: "m3" }, agents), "m3");
});

test("the rail lets go of an agent whose terminal has exited", () => {
  assert.equal(railSubject("m2", { kind: "settings" }, new Set(["m3"])), null);
  assert.equal(railSubject("m2", { kind: "term", address: "m3" }, new Set(["m3"])), "m3");
});
