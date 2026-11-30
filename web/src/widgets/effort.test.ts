import assert from "node:assert/strict";
import { test } from "node:test";
import { EFFORTS, effortFromSelect, effortToSelect } from "./effort.ts";

test("five effort levels, low to high, for every agent", () => {
  assert.deepEqual(EFFORTS, ["low", "medium", "high", "xhigh", "max"]);
});

test("the select value round-trips every level and Default", () => {
  for (const effort of [...EFFORTS, null]) {
    assert.equal(effortFromSelect(effortToSelect(effort)), effort);
  }
  assert.equal(effortToSelect(null), "");
});

test("an unknown select value falls back to Default", () => {
  assert.equal(effortFromSelect("ultra"), null);
  assert.equal(effortFromSelect("MAX"), null);
});
