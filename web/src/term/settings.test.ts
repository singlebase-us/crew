// 终端设置的纯函数：旧 cookie 读坏了不能炸、每项单独校验、app.toml 的值与设置对象来回翻译、
// 缩放到边上就停（热键本身在 keys/bindings.test.ts）。

import assert from "node:assert/strict";
import { test } from "node:test";
import { DEFAULT_VALUES, type SettingsValues } from "../prefs/appToml.ts";
import {
  DEFAULT_SETTINGS,
  effectiveFontSize,
  parseSettings,
  sanitize,
  termChanges,
  terminalOf,
  xtermCursorStyle,
  xtermScrollback,
  XTERM_SCROLLBACK_MAX,
  zoomed,
} from "./settings.ts";

const VALUES: SettingsValues = {
  ...DEFAULT_VALUES,
  "terminal.font_family": "Fira Code",
  "terminal.font_size": 16,
  "terminal.cursor_style": "line",
  "terminal.scrollback": 20000,
  "terminal.gpu_acceleration": "off",
  "terminal.theme.auto_detect": false,
  "terminal.theme.fixed": "dracula",
  "terminal.theme.dark": "rose-pine-moon",
};

test("terminalOf reads every field out of the app.toml values", () => {
  assert.deepEqual(terminalOf(VALUES, 2), {
    ...DEFAULT_SETTINGS,
    fontFamily: "Fira Code",
    fontSize: 16,
    cursorStyle: "line",
    scrollback: 20000,
    gpuAcceleration: "off",
    autoDetectColorScheme: false,
    colorTheme: "dracula",
    preferredDarkColorTheme: "rose-pine-moon",
    zoom: 2,
  });
});

test("termChanges names only the terminal keys that changed and never the zoom", () => {
  assert.deepEqual(termChanges(DEFAULT_SETTINGS, { ...DEFAULT_SETTINGS, fontSize: 16, scrollback: 0, zoom: 3 }), {
    "terminal.font_size": 16,
    "terminal.scrollback": 0,
  });
  assert.deepEqual(termChanges(DEFAULT_SETTINGS, DEFAULT_SETTINGS), {});
  // 反方向也一样：设置 → app.toml 的值 → 设置。
  assert.deepEqual(terminalOf({ ...DEFAULT_VALUES, ...termChanges(DEFAULT_SETTINGS, terminalOf(VALUES, 0)) }, 0), {
    ...terminalOf(VALUES, 0),
  });
});

test("the legacy crew-term cookie still reads into today's settings", () => {
  const cookie = encodeURIComponent(
    JSON.stringify({ fontFamily: "'Fira Code', monospace", fontSize: 16, cursorStyle: "line", colorTheme: "dracula", autoDetectColorScheme: false, zoom: 2 }),
  );
  assert.deepEqual(parseSettings(cookie), {
    ...DEFAULT_SETTINGS,
    fontFamily: "'Fira Code', monospace",
    fontSize: 16,
    cursorStyle: "line",
    colorTheme: "dracula",
    autoDetectColorScheme: false,
    zoom: 2,
  });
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
    scrollback: 1.5,
    colorTheme: "no-such-theme",
    autoDetectColorScheme: "yes",
    preferredDarkColorTheme: "rose-pine-moon",
    preferredLightColorTheme: 7,
    zoom: 1.5,
  });
  assert.deepEqual(got, { ...DEFAULT_SETTINGS, lineHeight: 1.2, fontWeightBold: "800", cursorBlink: true, preferredDarkColorTheme: "rose-pine-moon" });
  assert.equal(sanitize({ scrollback: -1 }).scrollback, DEFAULT_SETTINGS.scrollback);
  assert.equal(sanitize({ scrollback: 0 }).scrollback, 0);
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

test("the scrollback handed to xterm is capped where its array length would overflow", () => {
  // 文件里的值不设上限（§4.36.11 Q1），但 xterm 按 `rows + scrollback` 建数组：超过 2^32 − 1 抛 RangeError。
  assert.equal(XTERM_SCROLLBACK_MAX, 0xffff_ffff - 1000);
  assert.equal(xtermScrollback(XTERM_SCROLLBACK_MAX + 1), XTERM_SCROLLBACK_MAX);
  assert.equal(xtermScrollback(Number.MAX_SAFE_INTEGER), XTERM_SCROLLBACK_MAX);
  // 文件里的值不设上限：比上限小的原样交给 xterm。
  assert.equal(xtermScrollback(10_000_000), 10_000_000);
  assert.equal(xtermScrollback(8000), 8000);
  assert.equal(xtermScrollback(-5), 0);
});
