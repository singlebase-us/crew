// 停放终端的淘汰：n ≤ 3 不动，LRU 限 8 个活终端，TTL 只淘汰到剩 3 个，看得见的不动，输出不算活跃。

import assert from "node:assert/strict";
import { test } from "node:test";
import { IDLE_TTL_MS, KEEP_ALL_UNTIL, LIVE_BUDGET, type LiveEntry, toEvict, touched } from "./liveBudget.ts";

const MIN = 60_000;
const entry = (item: string, lastActive: number, visible = false, live = true): LiveEntry<string> => ({
  item,
  visible,
  live,
  lastActive,
});

test("nothing is evicted while three or fewer terminals are open", () => {
  const entries = [entry("a", 0), entry("b", 0), entry("c", 0, true)];
  assert.deepEqual(toEvict(entries, 10 * IDLE_TTL_MS), { evict: [], recheckAt: null });
  assert.equal(KEEP_ALL_UNTIL, 3);
});

test("over the live budget the least recently used hidden terminal is evicted first", () => {
  const entries = [entry("seen", 100, true)];
  for (let i = 0; i < 9; i += 1) entries.push(entry(`h${i}`, 50 - i));
  // 10 个活终端，预算 8：最久没用的两个（h8 = 42、h7 = 43）。
  assert.deepEqual(toEvict(entries, 100).evict, ["h8", "h7"]);
  assert.equal(LIVE_BUDGET, 8);
});

test("a hidden terminal idle past the TTL is evicted", () => {
  const now = 30 * MIN;
  const entries = [
    entry("seen", now, true),
    entry("old", now - IDLE_TTL_MS),
    entry("fresh", now - MIN),
    entry("recent", now - 2 * MIN),
    entry("gone", 0, false, false),
  ];
  assert.deepEqual(toEvict(entries, now).evict, ["old"]);
  assert.equal(IDLE_TTL_MS, 10 * MIN);
});

test("visible terminals are never evicted, even past the budget", () => {
  const entries: LiveEntry<string>[] = [];
  for (let i = 0; i < 10; i += 1) entries.push(entry(`v${i}`, 0, true));
  entries.push(entry("hidden", 5));
  assert.deepEqual(toEvict(entries, 10 * IDLE_TTL_MS).evict, ["hidden"]);
});

test("TTL eviction stops at three live terminals", () => {
  const now = 60 * MIN;
  const entries = [entry("seen", now, true), entry("a", 1), entry("b", 2), entry("c", 3), entry("d", 4)];
  // 5 个活终端，4 个看不见的都满 TTL：只淘汰最旧的两个，剩 3 个。
  assert.deepEqual(toEvict(entries, now), { evict: ["a", "b"], recheckAt: null });
});

test("the next check is due when the oldest hidden terminal reaches the TTL", () => {
  const entries = [entry("seen", 0, true), entry("a", 7 * MIN), entry("b", 3 * MIN), entry("c", 5 * MIN)];
  assert.deepEqual(toEvict(entries, 8 * MIN), { evict: [], recheckAt: 3 * MIN + IDLE_TTL_MS });
});

test("output alone does not count as activity", () => {
  assert.equal(touched(100, "output", 900), 100);
  for (const touch of ["input", "focus", "shown", "hidden"] as const) assert.equal(touched(100, touch, 900), 900);
  // 后台一直有输出、没人用过：照样满 TTL 淘汰。
  const now = 40 * MIN;
  const busy = touched(0, "output", now);
  const entries = [entry("seen", now, true), entry("busy", busy), entry("x", now), entry("y", now)];
  assert.deepEqual(toEvict(entries, now).evict, ["busy"]);
});
