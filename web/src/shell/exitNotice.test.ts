import assert from "node:assert/strict";
import { test } from "node:test";
import { EXIT_NOTICE_MS, exitNotice } from "./exitNotice.ts";

test("a non-zero exit code gives a notice and zero or unknown gives none", () => {
  assert.deepEqual(exitNotice("shell-1", 3), {
    msg: "{name} exited (exit code {code})",
    params: { name: "shell-1", code: "3" },
  });
  // 被信号结束时 shell 报 128+n；负数也照原样写出来。
  assert.deepEqual(exitNotice("alice", 130)?.params, { name: "alice", code: "130" });
  assert.deepEqual(exitNotice("alice", -1)?.params, { name: "alice", code: "-1" });
  assert.equal(exitNotice("shell-1", 0), null);
  assert.equal(exitNotice("shell-1", null), null);
  assert.equal(EXIT_NOTICE_MS, 5000);
});
