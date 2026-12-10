// 提交图的泳道分配（`graph.ts`）。

import assert from "node:assert/strict";
import { test } from "node:test";

import { graphRows, LANE_ANSI_ORDER, lanePalette } from "./graph.ts";

const c = (sha: string, ...parents: string[]) => ({ sha, parents });

test("a straight history stays in lane 0 with one line in and one line out", () => {
  const { rows, width } = graphRows([c("c", "b"), c("b", "a"), c("a")]);
  assert.equal(width, 1);
  assert.deepEqual(rows.map((row) => [row.lane, row.into, row.out, row.through]), [
    [0, [], [0], []],
    [0, [0], [0], []],
    [0, [0], [], []],
  ]);
});

test("a merge opens a second lane for the merged branch and closes it at the fork point", () => {
  // m = merge(b, x)；x 是分支上的提交，从 a 分出来；b 在主线上。
  const { rows, width } = graphRows([c("m", "b", "x"), c("b", "a"), c("x", "a"), c("a")]);
  assert.equal(width, 2);
  const [m, b, x, a] = rows;
  assert.deepEqual(m, { sha: "m", lane: 0, through: [], into: [], out: [0, 1] });
  assert.deepEqual(b, { sha: "b", lane: 0, through: [1], into: [0], out: [0] });
  assert.deepEqual(x, { sha: "x", lane: 1, through: [0], into: [1], out: [1] });
  // 分叉点：两条泳道都在等 a，都汇进这个点，第二条随即空出来。
  assert.deepEqual(a, { sha: "a", lane: 0, through: [], into: [0, 1], out: [] });
});

test("a branch tip with nothing waiting for it takes the first free lane", () => {
  const { rows } = graphRows([c("t", "a"), c("u", "a"), c("a")]);
  assert.deepEqual(rows.map((row) => row.lane), [0, 1, 0]);
  assert.deepEqual(rows[2]?.into, [0, 1]);
});

test("a freed lane is reused and trailing empty lanes do not widen the graph", () => {
  const log = [c("m2", "m1", "y"), c("y", "m1"), c("m1", "m0", "x"), c("x", "m0"), c("m0")];
  const { rows, width } = graphRows(log);
  assert.equal(width, 2);
  assert.deepEqual(rows.map((row) => row.lane), [0, 1, 0, 1, 0]);
});

test("a merge parent that another lane already waits for is joined, not given a new lane", () => {
  // 两个提交都把 a 当父提交：第二个合并的父提交 a 已有泳道在等，直接连过去。
  const { rows, width } = graphRows([c("p", "a"), c("q", "b", "a"), c("b", "a"), c("a")]);
  assert.equal(width, 2);
  assert.deepEqual(rows[1], { sha: "q", lane: 1, through: [0], into: [], out: [1, 0] });
});

test("a history cut by paging leaves the open lines running off the bottom", () => {
  const { rows } = graphRows([c("m", "b", "x"), c("b", "a")]);
  assert.deepEqual(rows[1], { sha: "b", lane: 0, through: [1], into: [0], out: [0] });
});

test("two branches open at the same time need three lanes and both close at their fork points", () => {
  // M15 合并 F4（从 M22 分出），M18 合并 F3（F3a → F3b → M21）：F4 的线一直开着跨过 F3 那一段。
  const log = [
    c("M15", "M16", "F4a"),
    c("M16", "M17"),
    c("F4a", "M22"),
    c("M17", "M18"),
    c("M18", "M19", "F3a"),
    c("M19", "M20"),
    c("F3a", "F3b"),
    c("M20", "M21"),
    c("F3b", "M21"),
    c("M21", "M22"),
    c("M22"),
  ];
  const { rows, width } = graphRows(log);
  assert.equal(width, 3);
  const at = (sha: string) => rows.find((row) => row.sha === sha);
  assert.equal(at("F4a")?.lane, 1);
  assert.equal(at("F3a")?.lane, 2);
  assert.deepEqual(at("M21")?.into, [0, 2]);
  assert.deepEqual(at("M22")?.into, [0, 1]);
});

test("lane colours follow the terminal's ANSI order blue, green, yellow, magenta, cyan and never use red", () => {
  const theme = { red: "#f00", brightRed: "#f66", blue: "#00f", green: "#0f0", yellow: "#ff0", magenta: "#f0f", cyan: "#0ff", brightBlue: "#66f", background: "#000" };
  assert.deepEqual(lanePalette(theme), ["#00f", "#0f0", "#ff0", "#f0f", "#0ff", "#66f"]);
  assert.equal(LANE_ANSI_ORDER.some((key) => key.toLowerCase().includes("red")), false);
  assert.deepEqual(lanePalette({}), []);
});
