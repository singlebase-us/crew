import assert from "node:assert/strict";
import { test } from "node:test";
import { titleMissing } from "./staffTitle.ts";

test("titleMissing treats blank and whitespace-only titles as missing", () => {
  assert.equal(titleMissing(""), true);
  assert.equal(titleMissing("  \t"), true);
  assert.equal(titleMissing("高级前端工程师"), false);
  assert.equal(titleMissing(" Frontend engineer "), false);
});
