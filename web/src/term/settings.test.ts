// 终端设置的纯函数：cookie 读坏了不能炸、每项单独校验、缩放到边上就停、热键只认那几个组合。

import assert from "node:assert/strict";
import { test } from "node:test";
import {
  DEFAULT_SETTINGS,
  effectiveFontSize,
  parseSettings,
  sanitize,
  serializeSettings,
  type KeyLike,
  wheelZoom,
  xtermCursorStyle,
  zoomAction,
  zoomed,
} from "./settings.ts";
import { CREW_DARK, CREW_LIGHT, resolveTheme, THEMES, ANSI_KEYS } from "./themes.ts";

test("defaults serialize to an empty object and read back", () => {
  assert.equal(serializeSettings(DEFAULT_SETTINGS), encodeURIComponent("{}"));
  assert.deepEqual(parseSettings(serializeSettings(DEFAULT_SETTINGS)), DEFAULT_SETTINGS);
});

test("a changed setting round-trips through the cookie value", () => {
  const changed = { ...DEFAULT_SETTINGS, fontFamily: "'Fira Code', monospace", fontSize: 16, cursorStyle: "line" as const, theme: "dracula", zoom: 2 };
  const value = serializeSettings(changed);
  assert.equal(value, encodeURIComponent('{"fontFamily":"\'Fira Code\', monospace","fontSize":16,"cursorStyle":"line","theme":"dracula","zoom":2}'));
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
    theme: "no-such-theme",
    zoom: 1.5,
  });
  assert.deepEqual(got, { ...DEFAULT_SETTINGS, lineHeight: 1.2, fontWeightBold: "800", cursorBlink: true });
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

function key(over: Partial<KeyLike>): KeyLike {
  return { key: "", code: "", ctrlKey: false, metaKey: false, altKey: false, ...over };
}

test("zoomAction knows Ctrl (Cmd on macOS) with = + - 0 and the keypad", () => {
  assert.equal(zoomAction(key({ ctrlKey: true, key: "=", code: "Equal" }), false), "in");
  assert.equal(zoomAction(key({ ctrlKey: true, key: "+", code: "Equal" }), false), "in");
  assert.equal(zoomAction(key({ ctrlKey: true, key: "+", code: "NumpadAdd" }), false), "in");
  assert.equal(zoomAction(key({ ctrlKey: true, key: "-", code: "Minus" }), false), "out");
  assert.equal(zoomAction(key({ ctrlKey: true, key: "-", code: "NumpadSubtract" }), false), "out");
  assert.equal(zoomAction(key({ ctrlKey: true, key: "0", code: "Digit0" }), false), "reset");
  assert.equal(zoomAction(key({ metaKey: true, key: "=", code: "Equal" }), true), "in");
});

test("zoomAction ignores everything else", () => {
  for (const [event, mac] of [
    [key({ key: "=", code: "Equal" }), false],
    [key({ ctrlKey: true, altKey: true, key: "=", code: "Equal" }), false],
    [key({ metaKey: true, key: "=", code: "Equal" }), false],
    [key({ ctrlKey: true, key: "=", code: "Equal" }), true],
    [key({ ctrlKey: true, key: "c", code: "KeyC" }), false],
    [key({ ctrlKey: true, key: "1", code: "Digit1" }), false],
  ] as const) {
    assert.equal(zoomAction(event, mac), null, JSON.stringify(event));
  }
});

test("wheelZoom makes one step per notch and carries trackpad remainders", () => {
  assert.deepEqual(wheelZoom(0, -100, 0), { carry: 0, steps: 1 });
  assert.deepEqual(wheelZoom(0, 100, 0), { carry: 0, steps: -1 });
  assert.deepEqual(wheelZoom(0, -30, 0), { carry: 30, steps: 0 });
  assert.deepEqual(wheelZoom(90, -30, 0), { carry: 20, steps: 1 });
  assert.deepEqual(wheelZoom(0, -3, 1), { carry: 20, steps: 1 });
  assert.deepEqual(wheelZoom(50, 5, 2), { carry: 0, steps: -1 });
});

test("xtermCursorStyle maps VS Code's line to xterm's bar", () => {
  assert.equal(xtermCursorStyle("line"), "bar");
  assert.equal(xtermCursorStyle("block"), "block");
  assert.equal(xtermCursorStyle("underline"), "underline");
});

test("every theme has all 16 ANSI colours plus the base colours", () => {
  const ids = new Set<string>();
  for (const theme of THEMES) {
    assert.ok(!ids.has(theme.id), theme.id);
    ids.add(theme.id);
    for (const k of [...ANSI_KEYS, "background", "foreground", "cursor", "cursorAccent", "selectionBackground"] as const) {
      assert.match(theme.colors[k] ?? "", /^#[0-9a-fA-F]{6}([0-9a-fA-F]{2})?$/, `${theme.id}.${k}`);
    }
  }
});

test("auto follows the interface; unknown ids fall back to auto", () => {
  assert.equal(resolveTheme("auto", "light"), CREW_LIGHT);
  assert.equal(resolveTheme("auto", "dark"), CREW_DARK);
  assert.equal(resolveTheme("gone", "light"), CREW_LIGHT);
  assert.equal(resolveTheme("dracula", "light").name, "Dracula");
});
