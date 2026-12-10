// `/api/changes/<地址>/diff|image` 的 query 形状，对照后端 `src/serve/mod.rs` 的解析与
// `tests/serve_changes.rs::commit_files_open_with_the_query_the_page_builds`（crew-rs#435）。

import assert from "node:assert/strict";
import { test } from "node:test";
import { changesFileQuery } from "./changesQuery.ts";

test("a commit file never sends staged, even when its row says staged", () => {
  assert.equal(changesFileQuery({ path: "a b.txt", orig: null, commit: "abc123", staged: true }), "path=a%20b.txt&commit=abc123");
  assert.equal(changesFileQuery({ path: "new", orig: "old", commit: "abc123", staged: false, side: "old" }), "path=new&side=old&orig=old&commit=abc123");
});

test("uncommitted files send staged=1 only for the staged copy", () => {
  assert.equal(changesFileQuery({ path: "x", orig: null, commit: null, staged: true }), "path=x&staged=1");
  assert.equal(changesFileQuery({ path: "x", orig: null, commit: null, staged: false }), "path=x");
});
