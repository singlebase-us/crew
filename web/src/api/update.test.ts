import assert from "node:assert/strict";
import { test } from "node:test";
import { parseUpdateLatest, parseUpdateView } from "./update.ts";

const view = { build: "release", current: "1.0.0", exe: "/bin/crew", updatable: true, problem: null, job: null };

test("an update view keeps the job outcome from its result", () => {
  const parsed = parseUpdateView({ ...view, job: { phase: "failed", log: ["a"], result: { problem: { error: "boom", hint: "retry" } } } });
  assert.deepEqual(parsed?.job, { phase: "failed", log: ["a"], problem: { error: "boom", hint: "retry" } });
  assert.equal(parseUpdateView(view)?.job, null);
});
test("an update view with a wrong shape is refused", () => {
  assert.equal(parseUpdateView({ ...view, updatable: "yes" }), null);
  assert.equal(parseUpdateView({ ...view, job: { phase: "paused", log: [] } }), null);
  assert.equal(parseUpdateView(null), null);
});
test("a latest reply needs current, latest and newer", () => {
  assert.deepEqual(parseUpdateLatest({ current: "1.0.0", latest: "1.1.0", newer: true }), { current: "1.0.0", latest: "1.1.0", newer: true, notes: null, notes_url: null });
  assert.equal(parseUpdateLatest({ current: "1.0.0", latest: "1.1.0" }), null);
});

test("latest notes accept at most 16384 UTF-8 bytes", () => {
  const base = { current: "1", latest: "2", newer: true };
  assert.equal(parseUpdateLatest({ ...base, notes: "é".repeat(8192) })?.notes?.length, 8192);
  assert.equal(parseUpdateLatest({ ...base, notes: "é".repeat(8193) })?.notes, null);
  assert.equal(parseUpdateLatest({ ...base, notes: 42 })?.notes, null);
});
