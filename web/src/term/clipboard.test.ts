// 终端右键菜单的剪贴板：成功与否、被拒时怎么办。假的剪贴板替掉 `navigator.clipboard`。

import assert from "node:assert/strict";
import { test } from "node:test";
import { copyText, pasteText, type ClipboardAccess } from "./clipboard.ts";

function clipboard(overrides: Partial<ClipboardAccess> = {}): ClipboardAccess & { written: string[] } {
  const written: string[] = [];
  return {
    written,
    writeText: async (text: string) => {
      written.push(text);
    },
    readText: async () => "from the clipboard",
    ...overrides,
  };
}

test("copy writes the terminal selection to the clipboard", async () => {
  const clip = clipboard();
  assert.equal(await copyText("hello", clip), true);
  assert.deepEqual(clip.written, ["hello"]);
});

test("copy of an empty selection writes nothing and counts as done", async () => {
  const clip = clipboard();
  assert.equal(await copyText("", clip), true);
  assert.deepEqual(clip.written, []);
});

test("copy reports a missing or refusing clipboard", async () => {
  assert.equal(await copyText("hello", null), false);
  const refused = clipboard({
    writeText: async () => {
      throw new Error("denied");
    },
  });
  assert.equal(await copyText("hello", refused), false);
});

test("paste hands the clipboard text to the terminal", async () => {
  const seen: string[] = [];
  assert.equal(await pasteText(clipboard(), (text) => seen.push(text)), true);
  assert.deepEqual(seen, ["from the clipboard"]);
});

test("paste of an empty clipboard pastes nothing and counts as done", async () => {
  const seen: string[] = [];
  assert.equal(await pasteText(clipboard({ readText: async () => "" }), (text) => seen.push(text)), true);
  assert.deepEqual(seen, []);
});

test("paste reports a missing or refusing clipboard", async () => {
  const seen: string[] = [];
  assert.equal(await pasteText(null, (text) => seen.push(text)), false);
  const refused = clipboard({
    readText: async () => {
      throw new Error("denied");
    },
  });
  assert.equal(await pasteText(refused, (text) => seen.push(text)), false);
  assert.deepEqual(seen, []);
});
