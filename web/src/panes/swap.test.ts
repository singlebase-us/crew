import assert from "node:assert/strict";
import { test } from "node:test";
import { bufferedPages } from "./swap.ts";

test("the page being replaced stays shown while the new one loads hidden", () => {
  assert.deepEqual(bufferedPages("alice", "bob"), [
    { key: "alice", shown: true },
    { key: "bob", shown: false },
  ]);
});

test("once the new page is ready only it is mounted", () => {
  assert.deepEqual(bufferedPages("bob", "bob"), [{ key: "bob", shown: true }]);
});
