import assert from "node:assert/strict";
import { test } from "node:test";

import { driftLines } from "./driftNotice.ts";

test("driftLines is null when the save has no warnings", () => {
  assert.equal(driftLines([]), null);
});

test("driftLines lists the line numbers and caps the list at five", () => {
  const one = driftLines([{ line: 3, message: "x" }]);
  assert.equal(one, "3");
  const five = driftLines([3, 4, 5, 6, 7].map((line) => ({ line, message: "x" })));
  assert.equal(five, "3, 4, 5, 6, 7");
  const many = driftLines([3, 4, 5, 6, 7, 8].map((line) => ({ line, message: "x" })));
  assert.equal(many, "3, 4, 5, 6, 7, …");
});
