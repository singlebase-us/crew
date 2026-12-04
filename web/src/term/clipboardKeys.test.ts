// 复制粘贴的键位：每个平台都测一遍（用户 2026-12-04 要的 Windows Ctrl+C / Ctrl+V）。
// 事实依据：Chromium 把 Ctrl+C / Ctrl+V / Ctrl+Shift+V 当成 copy / paste 命令，Ctrl+Shift+C 不是
// （证据：/home/p3g4s/crew-rs-work/evidence/term-clipboard-keys/probe-keyboard.mjs 的输出）。

import assert from "node:assert/strict";
import { test } from "node:test";
import { type Chord, clipboardAction, helpKeys, platformOf } from "./clipboardKeys.ts";

const chord = (key: string, code: string, mods: Partial<Chord> = {}): Chord => ({
  key,
  code,
  ctrlKey: false,
  metaKey: false,
  altKey: false,
  shiftKey: false,
  ...mods,
});

test("platformOf reads the OS out of navigator.platform", () => {
  assert.equal(platformOf("Win32"), "windows");
  assert.equal(platformOf("Win64"), "windows");
  assert.equal(platformOf("MacIntel"), "mac");
  assert.equal(platformOf("iPad"), "mac");
  assert.equal(platformOf("iPhone"), "mac");
  assert.equal(platformOf("Linux x86_64"), "linux");
  assert.equal(platformOf("Linux armv8l"), "linux");
});

test("Windows: Ctrl+C copies a selection and leaves the program alone without one", () => {
  const press = chord("c", "KeyC", { ctrlKey: true });
  assert.equal(clipboardAction(press, "windows", true), "native-copy");
  assert.equal(clipboardAction(press, "windows", false), "send");
});

test("Windows: Ctrl+V pastes, Ctrl+Shift+C copies, Ctrl+Shift+V pastes", () => {
  assert.equal(clipboardAction(chord("v", "KeyV", { ctrlKey: true }), "windows", false), "native-paste");
  assert.equal(clipboardAction(chord("V", "KeyV", { ctrlKey: true, shiftKey: true }), "windows", false), "native-paste");
  // 浏览器没有 Ctrl+Shift+C 这个加速键，得自己发一次 copy 事件；没有选区时也什么都不发。
  assert.equal(clipboardAction(chord("C", "KeyC", { ctrlKey: true, shiftKey: true }), "windows", true), "copy");
  assert.equal(clipboardAction(chord("C", "KeyC", { ctrlKey: true, shiftKey: true }), "windows", false), "copy");
});

test("Linux: Ctrl+C / Ctrl+V still reach the program, Ctrl+Shift+C / V copy and paste", () => {
  assert.equal(clipboardAction(chord("c", "KeyC", { ctrlKey: true }), "linux", true), "send");
  assert.equal(clipboardAction(chord("v", "KeyV", { ctrlKey: true }), "linux", false), "send");
  assert.equal(clipboardAction(chord("C", "KeyC", { ctrlKey: true, shiftKey: true }), "linux", true), "copy");
  assert.equal(clipboardAction(chord("V", "KeyV", { ctrlKey: true, shiftKey: true }), "linux", false), "native-paste");
});

test("macOS: Cmd+C / Cmd+V, and Ctrl+C / Ctrl+V still reach the program", () => {
  assert.equal(clipboardAction(chord("c", "KeyC", { metaKey: true }), "mac", true), "native-copy");
  assert.equal(clipboardAction(chord("v", "KeyV", { metaKey: true }), "mac", false), "native-paste");
  assert.equal(clipboardAction(chord("c", "KeyC", { ctrlKey: true }), "mac", true), "send");
  assert.equal(clipboardAction(chord("v", "KeyV", { ctrlKey: true }), "mac", false), "send");
});

test("other keys and other modifiers stay with the program", () => {
  for (const platform of ["windows", "linux", "mac"] as const) {
    assert.equal(clipboardAction(chord("x", "KeyX", { ctrlKey: true }), platform, true), "send", platform);
    assert.equal(clipboardAction(chord("c", "KeyC", { ctrlKey: true, altKey: true }), platform, true), "send", platform);
    assert.equal(clipboardAction(chord("c", "KeyC", { ctrlKey: true, metaKey: true }), platform, true), "send", platform);
    assert.equal(clipboardAction(chord("Enter", "Enter", { ctrlKey: true }), platform, false), "send", platform);
  }
});

test("the help dialog shows the keys each platform actually accepts", () => {
  assert.deepEqual(helpKeys("windows"), { copy: "Ctrl+C", paste: "Ctrl+V" });
  assert.deepEqual(helpKeys("linux"), { copy: "Ctrl+Shift+C", paste: "Ctrl+Shift+V" });
  assert.deepEqual(helpKeys("mac"), { copy: "Cmd+C", paste: "Cmd+V" });
});

test("the letter is read from the code so a non-English layout still copies", () => {
  // 俄文布局把 C 报成 `с`、V 报成 `м`，`code` 还是 KeyC / KeyV。
  assert.equal(clipboardAction(chord("с", "KeyC", { ctrlKey: true }), "windows", true), "native-copy");
  assert.equal(clipboardAction(chord("м", "KeyV", { ctrlKey: true }), "windows", false), "native-paste");
  // 没有 code 时退回 key（大写字母也认）。
  assert.equal(clipboardAction(chord("C", "", { ctrlKey: true, shiftKey: true }), "linux", true), "copy");
});
