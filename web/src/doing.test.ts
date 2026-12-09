import assert from "node:assert/strict";
import { test } from "node:test";
import { doingLine } from "./doing.ts";

test("doingLine folds whitespace and treats blank as nothing", () => {
  assert.equal(doingLine("  review\nthe  PR\t now "), "review the PR now");
  assert.equal(doingLine(""), null);
  assert.equal(doingLine("   \n "), null);
  assert.equal(doingLine(null), null);
  assert.equal(doingLine(undefined), null);
});
