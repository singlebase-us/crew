// 键的写法（解析、规范化、显示）与一次按键的候选（PLAN §4.39.3）。

import assert from "node:assert/strict";
import { test } from "node:test";
import { ariaKeys, canonical, displayKeys, parseKeys, printKeys, reasonText, seqText, strokeOf, strokeText, type KeyEventLike, type KeySeq } from "./chord.ts";

function seq(text: string): KeySeq {
  const parsed = parseKeys(text);
  if (!parsed.ok) throw new Error(`${text}: ${reasonText(parsed.reason)}`);
  return parsed.seq;
}

function reason(text: string): string {
  const parsed = parseKeys(text);
  assert.equal(parsed.ok, false, text);
  return parsed.ok ? "" : reasonText(parsed.reason);
}

function ev(over: Partial<KeyEventLike>): KeyEventLike {
  return { key: "", code: "", ctrlKey: false, metaKey: false, altKey: false, shiftKey: false, ...over };
}

/** 候选的文字，按顺序。 */
function candidates(over: Partial<KeyEventLike>): string[] {
  return strokeOf(ev(over)).map(strokeText);
}

test("key strings parse, normalise and print back", () => {
  for (const [written, normal] of [
    ["mod+shift+t", "mod+shift+t"],
    ["Shift+Mod+T", "mod+shift+t"],
    ["ctrl+tab", "ctrl+tab"],
    ["mod+k mod+left", "mod+k mod+left"],
    ["MOD+K  ", "mod+k"],
    ["alt+mod+Left", "mod+alt+left"],
    ["?", "?"],
    ["F10", "f10"],
    ["shift+f10", "shift+f10"],
    ["mod+numpad_add", "mod+numpad_add"],
  ] as const) {
    assert.equal(printKeys(seq(written)), normal, written);
    assert.equal(printKeys(seq(normal)), normal, normal);
  }
});

test("mod means Cmd on macOS and Ctrl elsewhere", () => {
  assert.equal(seqText(canonical(seq("mod+shift+t"), "mac")), "shift+meta+t");
  assert.equal(seqText(canonical(seq("mod+shift+t"), "windows")), "ctrl+shift+t");
  assert.equal(seqText(canonical(seq("mod+shift+t"), "linux")), "ctrl+shift+t");
  // 写明 ctrl 的不跟着平台变（macOS 上的 Ctrl+Tab）。
  assert.equal(seqText(canonical(seq("ctrl+tab"), "mac")), "ctrl+tab");
  assert.equal(displayKeys(seq("mod+shift+t"), "mac"), "Cmd+Shift+T");
  assert.equal(displayKeys(seq("mod+shift+t"), "windows"), "Ctrl+Shift+T");
});

test("aliases, plus and backslash parse to the same key", () => {
  for (const alias of ["cmd+s", "win+s", "super+s", "META+S"]) assert.equal(printKeys(seq(alias)), "meta+s", alias);
  assert.equal(printKeys(seq("mod+\\")), "mod+backslash");
  assert.equal(printKeys(seq("mod+backslash")), "mod+backslash");
  assert.equal(printKeys(seq("mod+plus")), "mod+plus");
  assert.equal(displayKeys(seq("mod+backslash"), "linux"), "Ctrl+\\");
});

test("bad key strings are refused with a reason", () => {
  assert.match(reason("ctrl+"), /no key after \+/u);
  assert.match(reason("ctrl+shift"), /only modifiers/u);
  assert.match(reason("hyper+a"), /not a modifier/u);
  assert.match(reason("mod+kk"), /not a key name/u);
  assert.match(reason("mod+a mod+b mod+c"), /at most two steps/u);
  assert.match(reason("mod+k  mod+left"), /one space/u);
  assert.match(reason(""), /empty/u);
  // 非美式字符只给不带修饰键的键（带修饰键的按物理位置认）。
  assert.match(reason("ctrl+ü"), /US keyboard/u);
  assert.equal(parseKeys("ü").ok, true);
});

test("shift in front of a printable character is refused", () => {
  assert.equal(reason("shift+?"), "Shift is part of the character: write ? instead");
  assert.match(reason("shift+a"), /Shift is part of the character/u);
  assert.match(reason("shift+/"), /Shift is part of the character/u);
  // 命名键与带修饰键的照常可以写 Shift。
  assert.equal(parseKeys("shift+f10").ok, true);
  assert.equal(parseKeys("mod+shift+=").ok, true);
});

test("a modified key gives the code candidate before the key candidate", () => {
  // AZERTY：写着 W 的键 code 是 KeyZ。
  assert.deepEqual(candidates({ ctrlKey: true, shiftKey: true, key: "W", code: "KeyZ" }), ["ctrl+shift+z", "ctrl+shift+w"]);
  // 两个一样只留一个。
  assert.deepEqual(candidates({ ctrlKey: true, key: "t", code: "KeyT" }), ["ctrl+t"]);
  // 合成事件 code 为空：只按 key。
  assert.deepEqual(candidates({ ctrlKey: true, altKey: true, key: "ArrowLeft" }), ["ctrl+alt+left"]);
  // 符号键上按出另一个字符：按字符的在前（德语键盘单独的 + 键在美式 ] 的位置、北欧的 + 在 - 的位置）。
  assert.deepEqual(candidates({ ctrlKey: true, key: "+", code: "BracketRight" }), ["ctrl+plus", "ctrl+]"]);
  assert.deepEqual(candidates({ ctrlKey: true, key: "+", code: "Minus" }), ["ctrl+plus", "ctrl+-"]);
  // 字母与数字照旧物理键在前（AZERTY 数字行 code Digit1、key &）。
  assert.deepEqual(candidates({ ctrlKey: true, key: "&", code: "Digit1" }), ["ctrl+1", "ctrl+&"]);
  // 小键盘关着 NumLock：方向键由第二个候选认到；小键盘数字与运算符不按 key 认。
  assert.deepEqual(candidates({ ctrlKey: true, key: "ArrowLeft", code: "Numpad4" }), ["ctrl+numpad4", "ctrl+left"]);
  assert.deepEqual(candidates({ ctrlKey: true, key: "1", code: "Numpad1" }), ["ctrl+numpad1"]);
  assert.deepEqual(candidates({ ctrlKey: true, key: "+", code: "NumpadAdd" }), ["ctrl+numpad_add"]);
});

test("an unmodified printable key ignores shift and a named key needs the exact shift", () => {
  assert.deepEqual(candidates({ shiftKey: true, key: "?", code: "Slash" }), ["?"]);
  // 德语键盘上 ? 是 Shift+ß。
  assert.deepEqual(candidates({ shiftKey: true, key: "?", code: "Minus" }), ["?"]);
  assert.deepEqual(candidates({ key: "/", code: "Slash" }), ["/"]);
  assert.deepEqual(candidates({ shiftKey: true, key: "A", code: "KeyA" }), ["a"]);
  assert.deepEqual(candidates({ key: "F10", code: "F10" }), ["f10"]);
  assert.deepEqual(candidates({ shiftKey: true, key: "F10", code: "F10" }), ["shift+f10"]);
  assert.deepEqual(candidates({ shiftKey: true, key: "ArrowLeft", code: "ArrowLeft" }), ["shift+left"]);
  assert.deepEqual(candidates({ key: " ", code: "Space" }), ["space"]);
  // 只有修饰键：没有候选。
  assert.deepEqual(candidates({ ctrlKey: true, key: "Control", code: "ControlLeft" }), []);
});

test("an IME composition gives no candidate and Process keeps only the code", () => {
  assert.deepEqual(candidates({ ctrlKey: true, key: "k", code: "KeyK", isComposing: true }), []);
  assert.deepEqual(candidates({ key: "a", code: "KeyA", isComposing: true }), []);
  assert.deepEqual(candidates({ ctrlKey: true, key: "Process", code: "KeyK" }), ["ctrl+k"]);
  assert.deepEqual(candidates({ key: "Process", code: "ArrowRight" }), ["right"]);
  assert.deepEqual(candidates({ key: "Process", code: "Backslash" }), ["backslash"]);
  // 按着 Shift 的符号键：不知道打出的是哪个字符，不认（Shift+/ 可能是 ?）；命名键照常。
  assert.deepEqual(candidates({ shiftKey: true, key: "Process", code: "Slash" }), []);
  assert.deepEqual(candidates({ shiftKey: true, key: "Process", code: "ArrowLeft" }), ["shift+left"]);
});

test("a second step that repeats the first step's modifiers normalises to the same chord", () => {
  for (const platform of ["mac", "windows", "linux"] as const) {
    assert.equal(seqText(canonical(seq("mod+k mod+left"), platform)), seqText(canonical(seq("mod+k left"), platform)), platform);
  }
  assert.equal(seqText(canonical(seq("mod+k mod+left"), "windows")), "ctrl+k left");
  assert.equal(seqText(canonical(seq("mod+k mod+left"), "mac")), "meta+k left");
  // 别的修饰键留着：Shift 不是第一步的修饰键。
  assert.equal(seqText(canonical(seq("mod+k mod+shift+left"), "linux")), "ctrl+k shift+left");
  // 显示照写法，不去掉第二步的修饰键。
  assert.equal(displayKeys(seq("mod+k mod+backslash"), "mac"), "Cmd+K Cmd+\\");
});

test("keys print per platform and as aria-keyshortcuts", () => {
  assert.equal(displayKeys(seq("mod+alt+left"), "mac"), "Cmd+Option+←");
  assert.equal(displayKeys(seq("mod+alt+left"), "windows"), "Ctrl+Alt+←");
  assert.equal(displayKeys(seq("meta+s"), "windows"), "Win+S");
  assert.equal(displayKeys(seq("meta+s"), "linux"), "Super+S");
  assert.equal(displayKeys(seq("ctrl+shift+tab"), "mac"), "Ctrl+Shift+Tab");
  assert.equal(displayKeys(seq("escape"), "linux"), "Esc");
  assert.equal(displayKeys(seq("?"), "linux"), "?");
  assert.equal(ariaKeys(seq("mod+shift+t"), "linux"), "Control+Shift+T");
  assert.equal(ariaKeys(seq("mod+shift+t"), "mac"), "Shift+Meta+T");
  assert.equal(ariaKeys(seq("mod+backslash"), "mac"), "Meta+Backslash");
  assert.equal(ariaKeys(seq("?"), "linux"), "?");
  // 两步键没有 ARIA 写法（空格在 aria-keyshortcuts 里分隔的是几种可选按法）。
  assert.equal(ariaKeys(seq("mod+k mod+backslash"), "linux"), null);
});
