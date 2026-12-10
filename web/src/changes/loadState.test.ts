// 右栏在同一个 worktree 的实例之间切换时不重新加载（crew-rs#438，PLAN §4.40.5）。

import assert from "node:assert/strict";
import { test } from "node:test";
import type { ChangesDetail, ChangesSummary } from "../api/types.ts";
import { heldDetail, historyKey, railHold, type RailMemory, railScope, worktreeRoot } from "./loadState.ts";

const detail = (address: string, worktree: string, branch: string | null = "feat/a"): ChangesDetail =>
  ({ address, worktree, branch, name: `name-${address}`, head: "h1", files: 2, file_list: [{ path: "a.txt" }] }) as ChangesDetail;
const summary = (address: string, branch: string | null = "feat/a"): ChangesSummary =>
  ({ address, branch, name: `name-${address}`, files: 3, cwd: "/w/repo", kind: "worktree", state: "ok", reason: null }) as ChangesSummary;

test("worktreeRoot only removes spelling differences of the same absolute path", () => {
  assert.equal(worktreeRoot("/w/repo/"), "/w/repo");
  assert.equal(worktreeRoot("/w//repo"), "/w/repo");
  assert.equal(worktreeRoot("C:\\w\\repo\\"), "c:/w/repo");
  assert.equal(worktreeRoot("/"), "/");
  assert.notEqual(worktreeRoot("/w/repo"), worktreeRoot("/w/repo-2"));
});

test("heldDetail keeps the shown content under the new instance inside one worktree", () => {
  const shown = detail("a", "/w/repo");
  const held = heldDetail("b", shown, "/w/repo/", summary("b"));
  // 内容（文件表、head、worktree）是留下的那份；地址、名字、文件数跟新实例走，标题、打开整页、点击、历史请求都用它。
  assert.equal(held?.address, "b");
  assert.equal(held?.name, "name-b");
  assert.equal(held?.files, 3);
  assert.equal(held?.file_list, shown.file_list);
  assert.equal(held?.worktree, "/w/repo");
  assert.equal(held?.head, "h1");
  // 列表里还没有新实例的摘要时，地址照样改成新实例的。
  assert.equal(heldDetail("b", shown, "/w/repo", undefined)?.address, "b");
  // 别的地址的摘要不拿来改写。
  assert.equal(heldDetail("b", shown, "/w/repo", summary("c"))?.name, "name-a");
});

test("heldDetail shows loading while the worktree of a new instance is unknown", () => {
  const shown = detail("a", "/w/repo");
  assert.equal(heldDetail("b", shown, undefined, undefined), null);
  assert.equal(heldDetail("b", shown, undefined, summary("b", null)), null);
  assert.equal(heldDetail("b", detail("a", "/w/repo", null), undefined, summary("b", "feat/b")), null);
  assert.equal(heldDetail("b", detail("a", "/w/repo", "feat/a"), undefined, summary("b", "feat/b")), null);
});

test("heldDetail does not take the same branch name in two projects for one worktree", () => {
  // 左栏列所有项目的实例：两个仓库都在 main，分支名相同，但项目（摘要里没有）未知，按不同处理。
  assert.equal(heldDetail("b", detail("a", "/w/repo", "main"), undefined, summary("b", "main")), null);
  // 详情回来后知道根不同，也一样。
  assert.equal(heldDetail("b", detail("a", "/w/repo", "main"), "/other/repo", summary("b", "main")), null);
});

test("heldDetail lets go when the new instance is known to be in another worktree", () => {
  assert.equal(heldDetail("b", detail("a", "/w/repo"), "/w/repo-2", summary("b")), null);
  // `/w/repo` 是 `/w/repo/sub` 的前缀，但不是同一个 worktree：不按字符串前缀猜。
  assert.equal(heldDetail("b", detail("a", "/w/repo"), "/w/repo/sub", summary("b")), null);
  assert.equal(heldDetail("a", detail("a", "/w/repo"), "/w/repo", summary("a")), null);
  assert.equal(heldDetail("b", null, "/w/repo", summary("b")), null);
});

test("railHold remembers the worktree of each fresh detail and holds by it", () => {
  const memory: RailMemory = { shown: null, roots: new Map() };
  const a = detail("a", "/w/repo");
  const b = detail("b", "/w/repo");
  const c = detail("c", "/w/other", "feat/c");
  // 第一次什么都没有：不留。
  assert.equal(railHold(memory, "a", null, summary("a")), null);
  assert.equal(railHold(memory, "a", a, summary("a")), null);
  assert.equal(memory.shown, a);
  // 第一次切到 b：worktree 未知，照旧「载入中」。
  assert.equal(railHold(memory, "b", null, summary("b")), null);
  assert.equal(railHold(memory, "b", b, summary("b")), null);
  // 切回 a：两边都记过同一个根，按 a 改写 b 的那份。
  assert.equal(railHold(memory, "a", null, summary("a"))?.address, "a");
  // 重复调用不改记忆：改写出来的那份不当成 a 自己的。
  assert.equal(memory.shown, b);
  assert.equal(railHold(memory, "a", null, summary("a"))?.address, "a");
  assert.equal(railHold(memory, "c", c, summary("c", "feat/c")), null);
  // 从 c 切到 a：a 记过的根是 /w/repo，与 c 不同，照旧「载入中」——哪怕列表里分支看不出来（detached）。
  assert.equal(railHold(memory, "a", null, summary("a", null)), null);
  assert.equal(railHold(memory, null, null, undefined), null);
});

test("the history key stays the same for instances of one worktree and changes across worktrees", () => {
  const key = (address: string, root: string | undefined) => historyKey(railScope(address, root), "h1", 30);
  assert.equal(key("a", "/w/repo"), key("b", "/w/repo/"));
  assert.notEqual(key("a", "/w/repo"), key("b", "/w/repo-2"));
  assert.notEqual(key("a", undefined), key("b", undefined));
});
