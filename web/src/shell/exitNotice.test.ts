import assert from "node:assert/strict";
import { test } from "node:test";
import { EXIT_NOTICE_MS, exitNotice } from "./exitNotice.ts";

test("a non-zero exit code gives a notice and zero or unknown gives none", () => {
  assert.deepEqual(exitNotice("alice", 3, false), {
    msg: "{name} exited (exit code {code})",
    params: { name: "alice", code: "3" },
  });
  // 被信号结束时 shell 报 128+n；负数也照原样写出来。
  assert.deepEqual(exitNotice("alice", 130, false)?.params, { name: "alice", code: "130" });
  assert.deepEqual(exitNotice("alice", -1, false)?.params, { name: "alice", code: "-1" });
  assert.equal(exitNotice("alice", 0, false), null);
  assert.equal(exitNotice("alice", null, false), null);
  assert.equal(EXIT_NOTICE_MS, 5000);
});

test("a page shell that exits non-zero gets no notice", () => {
  assert.equal(exitNotice("shell-1", 3, true), null);
  assert.equal(exitNotice("shell-1", 130, true), null);
  assert.equal(exitNotice("shell-1", -1, true), null);
});
