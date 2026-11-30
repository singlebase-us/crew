// 终端设置的纯函数：cookie 读坏了不能炸、每项单独校验、缩放到边上就停（热键本身在 keys/bindings.test.ts）。

import assert from "node:assert/strict";
import { test } from "node:test";
import {
  DEFAULT_SETTINGS,
  effectiveFontSize,
  parseSettings,
  sanitize,
  serializeSettings,
  xtermCursorStyle,
  zoomed,
} from "./settings.ts";

test("defaults serialize to an empty object and read back", () => {
  assert.equal(serializeSettings(DEFAULT_SETTINGS), encodeURIComponent("{}"));
  assert.deepEqual(parseSettings(serializeSettings(DEFAULT_SETTINGS)), DEFAULT_SETTINGS);
});

test("a changed setting round-trips through the cookie value", () => {
  const changed = { ...DEFAULT_SETTINGS, fontFamily: "'Fira Code', monospace", fontSize: 16, cursorStyle: "line" as const, autoDetectColorScheme: false, colorTheme: "dracula", zoom: 2 };
  const value = serializeSettings(changed);
  assert.equal(value, encodeURIComponent('{"fontFamily":"\'Fira Code\', monospace","fontSize":16,"cursorStyle":"line","colorTheme":"dracula","autoDetectColorScheme":false,"zoom":2}'));
  assert.ok(!/[;, ]/.test(value), value);
  assert.deepEqual(parseSettings(value), changed);
});

test("missing or broken cookies give the defaults", () => {
  for (const raw of [null, "", "%", "not-json", encodeURIComponent("[1]"), encodeURIComponent("null")]) {
    assert.deepEqual(parseSettings(raw), DEFAULT_SETTINGS, String(raw));
  }
});

test("sanitize replaces only the bad fields", () => {
  const got = sanitize({
    fontFamily: "x; Path=/",
    fontSize: 200,
    lineHeight: 1.2,
    letterSpacing: "2",
    fontWeight: "550",
    fontWeightBold: "800",
    cursorStyle: "bar",
    cursorBlink: true,
    colorTheme: "no-such-theme",
    autoDetectColorScheme: "yes",
    preferredDarkColorTheme: "rose-pine-moon",
    preferredLightColorTheme: 7,
    zoom: 1.5,
  });
  assert.deepEqual(got, { ...DEFAULT_SETTINGS, lineHeight: 1.2, fontWeightBold: "800", cursorBlink: true, preferredDarkColorTheme: "rose-pine-moon" });
});

test("a stored zoom is pulled back inside 6..100", () => {
  assert.equal(sanitize({ fontSize: 90, zoom: 30 }).zoom, 10);
  assert.equal(sanitize({ fontSize: 8, zoom: -9 }).zoom, -2);
});

test("zoom steps by 1 and stops at the limits; reset goes back to the set size", () => {
  let s = { ...DEFAULT_SETTINGS, fontSize: 99 };
  s = zoomed(s, "in");
  assert.equal(effectiveFontSize(s), 100);
  assert.equal(zoomed(s, "in"), s, "stays the same object at the top");
  s = zoomed(zoomed(s, "out"), "out");
  assert.equal(effectiveFontSize(s), 98);
  assert.equal(effectiveFontSize(zoomed(s, "reset")), 99);
  const small = { ...DEFAULT_SETTINGS, fontSize: 6 };
  assert.equal(zoomed(small, "out"), small);
});

test("xtermCursorStyle maps VS Code's line to xterm's bar", () => {
  assert.equal(xtermCursorStyle("line"), "bar");
  assert.equal(xtermCursorStyle("block"), "block");
  assert.equal(xtermCursorStyle("underline"), "underline");
});
