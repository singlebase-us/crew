import assert from "node:assert/strict";
import test from "node:test";

import { LIVE_CWD_MS, cwdFor, cwdWanted, readCwd, withCwd, withoutCwd } from "./liveCwd.ts";

test("the focused pane's directory is read first, then the rest on a slow timer", () => {
  const last = new Map<string, number>();
  // 第一次：聚焦的那一格和别的格子都要问。
  assert.deepEqual(cwdWanted("t1", ["t1", "t2"], last, 1_000), ["t1", "t2"]);
  // 刚问过的不再问；只有到点的才问。
  last.set("t1", 1_000);
  last.set("t2", 1_000);
  assert.deepEqual(cwdWanted("t1", ["t1", "t2"], last, 1_000 + LIVE_CWD_MS - 1), []);
  assert.deepEqual(cwdWanted("t1", ["t1", "t2"], last, 1_000 + LIVE_CWD_MS), ["t1", "t2"]);
});

test("switching focus reads that terminal right away even if it was just read", () => {
  const last = new Map([
    ["t1", 1_000],
    ["t2", 1_000],
  ]);
  // t2 刚问过，但用户刚切到它——立刻再问一次，标题栏不能停在旧目录上。
  assert.deepEqual(cwdWanted("t2", ["t1"], last, 1_500, 60_000, true), ["t2"]);
  // 焦点没变时它照常按慢轮询走，不因为「聚焦着」就每轮都问。
  assert.deepEqual(cwdWanted("t2", ["t1"], last, 1_500, 60_000), []);
  // 聚焦的那一格不在开着的终端里（空工作区 / 协作图）时只问开着的那些。
  assert.deepEqual(cwdWanted(null, ["t1"], last, 1_500, 60_000, true), []);
});

test("a directory read back is kept per address, and a failed read changes nothing", () => {
  let list: readonly { address: string; cwd: string }[] = [];
  list = withCwd(list, readCwd({ address: "t1", cwd: "/w/repo", source: "launch" }));
  assert.deepEqual(list, [{ address: "t1", cwd: "/w/repo" }]);
  // 同一个目录再读一次：对象不变，免得白白重渲染。
  assert.equal(
    withCwd(list, readCwd({ address: "t1", cwd: "/w/repo", source: "foreground" })),
    list,
  );
  // `cd` 之后读到新目录：替换掉旧的，不新增一条。
  list = withCwd(list, readCwd({ address: "t1", cwd: "/w/repo/src", source: "foreground" }));
  assert.deepEqual(list, [{ address: "t1", cwd: "/w/repo/src" }]);
  list = withCwd(list, readCwd({ address: "t2", cwd: "/tmp", source: "foreground" }));
  assert.deepEqual(list, [
    { address: "t1", cwd: "/w/repo/src" },
    { address: "t2", cwd: "/tmp" },
  ]);
});

test("a failed read forgets the address, so the launch directory shows again", () => {
  const list = withCwd([], readCwd({ address: "t1", cwd: "/w/repo/src", source: "foreground" }));
  assert.deepEqual(withoutCwd(list, "t1"), []);
  // 不在表里的地址：原对象返回，免得白白重渲染。
  assert.equal(withoutCwd(list, "t2"), list);
  assert.equal(cwdFor(withoutCwd(list, "t1"), "t1", "/w/repo"), "/w/repo");
});

test("the live directory wins, and the launch directory is the fallback when the read failed", () => {
  const list = [{ address: "t1", cwd: "/w/repo/src" }];
  assert.equal(cwdFor(list, "t1", "/w/repo"), "/w/repo/src");
  // 还没读到 / 读失败：用 `/api/instances` 里的启动目录，与 WK4 之前的表现一致。
  assert.equal(cwdFor(list, "t2", "/w/repo"), "/w/repo");
  // 两者都没有：标题栏不显示目录，新 shell 交给服务端用项目根。
  assert.equal(cwdFor(list, "t3", null), null);
});
