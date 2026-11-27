// 记忆页纯函数的单元测试（PLAN §4.19 MI4）。
// 跑法：make web-test（node --experimental-strip-types --test 'web/src/**/*.test.ts'）。

import assert from "node:assert/strict";
import { test } from "node:test";
import {
  addProblem,
  buildAdd,
  DEFAULT_MEMORY_LIMITS,
  editPlan,
  injectCost,
  memoryUsage,
  notSameAs,
  textCount,
  titleCount,
} from "./memoryForm.ts";

const limits = DEFAULT_MEMORY_LIMITS;

test("titleCount: 按码点数、去掉首尾空白，超过上限才算 over", () => {
  assert.deepEqual(titleCount("  评审先跑 tsc  ", 60), { n: 8, max: 60, over: false });
  assert.deepEqual(titleCount("😀".repeat(60), 60), { n: 60, max: 60, over: false });
  assert.deepEqual(titleCount("x".repeat(61), 60), { n: 61, max: 60, over: true });
  assert.deepEqual(titleCount("   ", 60), { n: 0, max: 60, over: false });
});

test("textCount: 有标题用 800 上限，没有标题用 300", () => {
  const body = "字".repeat(301);
  assert.deepEqual(textCount(body, true, limits), { n: 301, max: 800, over: false });
  assert.deepEqual(textCount(body, false, limits), { n: 301, max: 300, over: true });
});

test("injectCost: 有标题且没置顶按标题，置顶或没标题按正文", () => {
  assert.equal(injectCost({ title: "短标题", text: "很长的正文".repeat(10), pinned: false }), 3);
  assert.equal(injectCost({ title: "短标题", text: "正文五个字", pinned: true }), 5);
  assert.equal(injectCost({ title: null, text: "正文五个字", pinned: false }), 5);
});

test("memoryUsage: 条数与注入成本求和，任一到上限即 full", () => {
  const rows = [
    { title: "abc", text: "x".repeat(500), pinned: false },
    { title: null, text: "hello", pinned: false },
  ];
  assert.deepEqual(memoryUsage(rows, limits), { entries: 2, cost: 8, full: false });
  assert.equal(memoryUsage(rows, { ...limits, inject: 8 }).full, true);
  assert.equal(memoryUsage(rows, { ...limits, entries: 2 }).full, true);
  assert.deepEqual(memoryUsage([], limits), { entries: 0, cost: 0, full: false });
});

test("addProblem: 先要标题，再要正文", () => {
  assert.equal(addProblem(" ", "body"), "Write a one-line title first: when it applies and what to do.");
  assert.equal(addProblem("title", "  "), "Write the details first, then click \"Add\".");
  assert.equal(addProblem("title", "body"), null);
});

test("editPlan: 只发改了的字段，没改就是 unchanged", () => {
  const base = { title: "旧标题", text: "旧正文" };
  assert.deepEqual(editPlan(base, "旧标题", "旧正文"), { kind: "unchanged" });
  assert.deepEqual(editPlan(base, " 新标题 ", "旧正文"), { kind: "patch", patch: { title: "新标题" } });
  assert.deepEqual(editPlan(base, "旧标题", "新正文"), { kind: "patch", patch: { text: "新正文" } });
  assert.deepEqual(editPlan(base, "新标题", "新正文"), {
    kind: "patch",
    patch: { title: "新标题", text: "新正文" },
  });
});

test("editPlan: 已有标题不能清空、正文不能为空", () => {
  assert.equal(editPlan({ title: "t", text: "x" }, "  ", "x").kind, "problem");
  assert.equal(editPlan({ title: "t", text: "x" }, "t", " ").kind, "problem");
});

test("editPlan: 没有标题的旧条目可以补标题，留空就继续不设", () => {
  const base = { title: null, text: "旧正文" };
  assert.deepEqual(editPlan(base, "", "旧正文"), { kind: "unchanged" });
  assert.deepEqual(editPlan(base, "补上标题", "旧正文"), { kind: "patch", patch: { title: "补上标题" } });
});

test("notSameAs: 全部候选 id，顺序不变", () => {
  assert.deepEqual(
    notSameAs([
      { id: "0003", title: "a", score: 0.4 },
      { id: "0001", title: null, score: 0.2 },
    ]),
    ["0003", "0001"],
  );
});

test("buildAdd: 新增一律是全局记忆，请求体里没有 project", () => {
  const body = buildAdd("  A title  ", "  details  ", null);
  assert.deepEqual(body, { title: "A title", text: "details" });
  // 后端缺省就是全局；带上 project 会把新记忆收窄到当前目录（任务 #221 第 3 条）。
  assert.equal("project" in body, false);
  assert.deepEqual(buildAdd("t", "x", ["abc1"]), {
    title: "t",
    text: "x",
    not_same_as: ["abc1"],
  });
});
