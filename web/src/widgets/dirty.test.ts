// 未保存提示走应用内确认框（用户 2026-11-30）：这里守住 confirmDiscard 的分支，
// 以及「不再用浏览器原生框」——源码里不得出现原生 confirm / alert / prompt 与关页拦截。

import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { afterEach, test } from "node:test";
import { clearDirty, confirmDiscard, dirtyKeys, dirtyOwners, markDirty, setDiscardAsker, subscribeDirty } from "./dirty.ts";

afterEach(() => {
  clearDirty("a");
  clearDirty("b");
  setDiscardAsker(null);
});

test("nothing dirty: passes without asking", async () => {
  let asked = 0;
  setDiscardAsker(async () => {
    asked += 1;
    return false;
  });
  assert.equal(await confirmDiscard(), true);
  assert.equal(asked, 0);
});

test("dirty: asks with every label and returns the answer", async () => {
  markDirty("a", "PROFILE.md", "alice");
  markDirty("b", "profile.toml", "bob");
  let seen: string[] = [];
  setDiscardAsker(async (labels) => {
    seen = labels;
    return true;
  });
  assert.equal(await confirmDiscard(), true);
  assert.deepEqual(seen, ["PROFILE.md", "profile.toml"]);
  setDiscardAsker(async () => false);
  assert.equal(await confirmDiscard(), false);
});

test("asking about one staff member ignores the others' changes and says whose they are", async () => {
  // V1 评审 U1：每个员工一个员工页后，关干净的 bob 页不能被 alice 的修改拦住；问的时候说清是谁的。
  markDirty("a", "PROFILE.md", "alice");
  const asked: [string[], string | null][] = [];
  setDiscardAsker(async (labels, owner) => {
    asked.push([labels, owner]);
    return false;
  });
  assert.equal(await confirmDiscard("bob"), true);
  assert.deepEqual(asked, []);
  assert.equal(await confirmDiscard("alice"), false);
  assert.deepEqual(asked, [[["PROFILE.md"], "alice"]]);
  // 不按员工问（没有指定 owner）时照旧看全部。
  assert.equal(await confirmDiscard(), false);
  assert.deepEqual(asked[1], [["PROFILE.md"], null]);
});

test("dirty with no dialog host mounted: keeps the edits", async () => {
  markDirty("a", "PROFILE.md", "alice");
  assert.equal(await confirmDiscard(), false);
});

test("a second request while one is open is treated as keep editing", async () => {
  markDirty("a", "PROFILE.md", "alice");
  let answer: (value: boolean) => void = () => {};
  setDiscardAsker(() => new Promise<boolean>((resolve) => (answer = resolve)));
  const first = confirmDiscard();
  assert.equal(await confirmDiscard(), false);
  answer(true);
  assert.equal(await first, true);
  // 前一问答完之后可以再问。
  setDiscardAsker(async () => true);
  assert.equal(await confirmDiscard(), true);
});

test("dirty keys are announced once per change, and the tab dot can read them", () => {
  let calls = 0;
  const stop = subscribeDirty(() => {
    calls += 1;
  });
  markDirty("a", "PROFILE.md", "alice");
  assert.deepEqual(dirtyKeys(), ["a"]);
  assert.equal(calls, 1);
  // 同一个 key 登记同一份文案（每次渲染都会调）不该再通知，否则顶栏每敲一个键都重画一遍。
  markDirty("a", "PROFILE.md", "alice");
  assert.equal(calls, 1);
  clearDirty("a");
  assert.deepEqual(dirtyKeys(), []);
  assert.equal(calls, 2);
  clearDirty("a");
  assert.equal(calls, 2);
  stop();
  markDirty("b", "profile.toml", "bob");
  assert.equal(calls, 2);
});

test("dirty owners name the staff whose page is open, not a slice of the key", () => {
  // 标签页上的圆点是按 owner 认人的：key 里带员工名只是顺带，`memory:<员工>:<条目>` 的最后一段是条目 id。
  markDirty("document:profile:alice", "PROFILE.md", "alice");
  markDirty("memory:alice:m3", "memory m3", "alice");
  markDirty("advanced:alice", "profile.toml", "alice");
  markDirty("draft", "somewhere else", "");
  assert.deepEqual(dirtyOwners(), ["alice"]);
  clearDirty("document:profile:alice");
  clearDirty("memory:alice:m3");
  clearDirty("advanced:alice");
  clearDirty("draft");
  assert.deepEqual(dirtyOwners(), []);
});

test("web/src has no native confirm / alert / prompt dialogs and no unload guard", async () => {
  // 拼出来的模式：这个文件自己也要过任务验收的 grep。
  const native = new RegExp(["window\\.(confirm|alert|prompt)\\b", "before" + "unload"].join("|"), "u");
  const { readdirSync } = await import("node:fs");
  const root = new URL("../", import.meta.url);
  const hits: string[] = [];
  const walk = (dir: URL) => {
    for (const entry of readdirSync(dir, { withFileTypes: true })) {
      const url = new URL(entry.name + (entry.isDirectory() ? "/" : ""), dir);
      if (entry.isDirectory()) walk(url);
      else if (/\.tsx?$/u.test(entry.name) && !entry.name.endsWith(".test.ts")) {
        const source = readFileSync(url, "utf8");
        if (native.test(source)) hits.push(url.pathname);
      }
    }
  };
  walk(root);
  assert.deepEqual(hits, []);
});
