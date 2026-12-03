import assert from "node:assert/strict";
import { test } from "node:test";
import { doingLine, reportsToNote } from "./doing.ts";

test("doingLine folds whitespace and treats blank as nothing", () => {
  assert.equal(doingLine("  review\nthe  PR\t now "), "review the PR now");
  assert.equal(doingLine(""), null);
  assert.equal(doingLine("   \n "), null);
  assert.equal(doingLine(null), null);
  assert.equal(doingLine(undefined), null);
});

test("reportsToNote names the target and marks a fallback", () => {
  assert.deepEqual(reportsToNote({ name: "senior-be-x", address: "t2", source: "label" }), { target: "senior-be-x", fallback: null });
  assert.deepEqual(reportsToNote({ name: null, address: "t9", source: "commander" }), { target: "t9", fallback: "commander" });
  assert.equal(reportsToNote(null), null);
  assert.equal(reportsToNote(undefined), null);
});
