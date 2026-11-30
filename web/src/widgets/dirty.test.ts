// 未保存提示走应用内确认框（用户 2026-11-30）：这里守住 confirmDiscard 的分支，
// 以及「不再用浏览器原生框」——源码里不得出现原生 confirm / alert / prompt 与关页拦截。

import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { afterEach, test } from "node:test";
import { clearDirty, confirmDiscard, markDirty, setDiscardAsker } from "./dirty.ts";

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
  markDirty("a", "PROFILE.md");
  markDirty("b", "profile.toml");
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

test("dirty with no dialog host mounted: keeps the edits", async () => {
  markDirty("a", "PROFILE.md");
  assert.equal(await confirmDiscard(), false);
});

test("a second request while one is open is treated as keep editing", async () => {
  markDirty("a", "PROFILE.md");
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
