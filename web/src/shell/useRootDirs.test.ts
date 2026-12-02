// 根节点目录的读取节奏（用户 2026-12-02）：30 秒一次、去重、首次必读。

import assert from "node:assert/strict";
import { test } from "node:test";
import { ROOT_DIR_MS, rootDirsDue, rootDirsKey } from "./rootDirs.ts";

test("rootDirsDue reads each root once and then waits a full interval", () => {
  const asked = new Map<string, number>([["t1", 1000]]);
  assert.deepEqual(rootDirsDue(["t1", "t2", "t2"], asked, 1000), ["t2"]);
  // t2 还没问过：立刻问；问过之后要等满一个间隔。
  const both = new Map([["t1", 1000], ["t2", 1000]]);
  assert.deepEqual(rootDirsDue(["t1", "t2"], both, 1000 + ROOT_DIR_MS - 1), []);
  assert.deepEqual(rootDirsDue(["t1", "t2"], both, 1000 + ROOT_DIR_MS), ["t1", "t2"]);
  assert.deepEqual(rootDirsDue([], asked, 5000), []);
});

test("rootDirsKey compares the set of roots, not the array", () => {
  // `/api/instances` 每 3 秒给一个新数组：内容一样时键必须一样，否则 effect 每轮重跑、答复被丢（评审 P3）。
  assert.equal(rootDirsKey(["t14m", "t12j"]), rootDirsKey(["t12j", "t14m"]));
  assert.equal(rootDirsKey(["t14m", "t14m"]), rootDirsKey(["t14m"]));
  assert.notEqual(rootDirsKey(["t14m"]), rootDirsKey(["t14m", "t12j"]));
  assert.equal(rootDirsKey([]), "[]");
  // 分隔符不会把两个地址拼成一个键。
  assert.notEqual(rootDirsKey(["a", "b"]), rootDirsKey(["a\u0000b"]));
});
