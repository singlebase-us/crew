// 选主题与内置 crew 主题（ADR 0009 §3.3、§3.10）。跑法：make web-test。

import assert from "node:assert/strict";
import { test } from "node:test";
import crew from "./schemes/crew.json" with { type: "json" };
import { CREW, resolveTheme, sameTheme, themeOf } from "./resolve.ts";
import { CSS_TOKENS, TERMINAL_ANSI_KEYS, isColor } from "./tokens.ts";

test("crew.json has a dark and a light theme with all 13 interface keys, 16 ANSI colours and a selection", () => {
  assert.deepEqual(
    crew.themes.map((theme) => [theme.name, theme.appearance]),
    [
      ["crew Dark", "dark"],
      ["crew Light", "light"],
    ],
  );
  for (const theme of crew.themes) {
    const style = theme.style as Record<string, unknown>;
    for (const [, key] of CSS_TOKENS) assert.ok(isColor(style[key]), `${theme.name}: ${key}`);
    for (const key of TERMINAL_ANSI_KEYS) assert.ok(isColor(style[key]), `${theme.name}: ${key}`);
    assert.ok(isColor(theme.style.players[0]?.selection), `${theme.name}: players[0].selection`);
  }
});

test("the built-in themes keep the colours app.css had before the move", () => {
  // 迁移前 `app.css` 三块颜色定义里的值（ADR 0009 §3.3 的「= 现值」），`--shadow` 是新增的黑。
  assert.deepEqual(CREW.dark.css, {
    "--bg": "#0B0C0E", "--panel": "#111316", "--panel2": "#171A1E", "--line": "#23262B", "--line2": "#2E3238",
    "--fg": "#E7E9EC", "--muted": "#9BA1A9", "--faint": "#80868F", "--accent": "#E5A44C",
    "--w": "#58A6FF", "--b": "#F0883E", "--d": "#3FB950", "--shadow": "#000000",
  });
  assert.deepEqual(CREW.light.css, {
    "--bg": "#F6F7F9", "--panel": "#FFFFFF", "--panel2": "#EEF1F4", "--line": "#E1E4E8", "--line2": "#CDD3DA",
    "--fg": "#1F2328", "--muted": "#57606A", "--faint": "#636C76", "--accent": "#9A5B00",
    "--w": "#0969DA", "--b": "#B04600", "--d": "#17733A", "--shadow": "#000000",
  });
});

test("dark and light pick that theme whatever the system says; system follows the system", () => {
  for (const systemDark of [true, false]) {
    assert.equal(resolveTheme("dark", systemDark), CREW.dark);
    assert.equal(resolveTheme("light", systemDark), CREW.light);
  }
  assert.equal(resolveTheme("system", true), CREW.dark);
  assert.equal(resolveTheme("system", false), CREW.light);
  assert.equal(CREW.dark.appearance, "dark");
  assert.equal(CREW.light.appearance, "light");
});

test("themeOf gives null for a missing appearance, a missing key or a value that is not a colour", () => {
  const style = Object.fromEntries(CSS_TOKENS.map(([, key]) => [key, "#123456"]));
  assert.notEqual(themeOf({ themes: [{ name: "x", appearance: "dark", style }] }, "dark"), null);
  assert.equal(themeOf({ themes: [{ name: "x", appearance: "dark", style }] }, "light"), null);
  assert.equal(themeOf({ themes: [{ name: "x", appearance: "dark", style: { ...style, text: undefined } }] }, "dark"), null);
  assert.equal(themeOf({ themes: [{ name: "x", appearance: "dark", style: { ...style, text: "red" } }] }, "dark"), null);
});

test("sameTheme compares name, appearance and every colour", () => {
  assert.ok(sameTheme(CREW.dark, { ...CREW.dark, css: { ...CREW.dark.css } }));
  assert.ok(!sameTheme(CREW.dark, CREW.light));
  assert.ok(!sameTheme(CREW.dark, { ...CREW.dark, css: { ...CREW.dark.css, "--fg": "#FFFFFF" } }));
  assert.ok(!sameTheme(CREW.dark, { ...CREW.dark, appearance: "light" }));
});

test("isColor takes only #rgb, #rgba, #rrggbb and #rrggbbaa", () => {
  for (const ok of ["#abc", "#ABCD", "#0b0c0e", "#0B0C0E80"]) assert.ok(isColor(ok), ok);
  for (const bad of ["abc", "#ab", "#abcde", "#0b0c0e8", "rgb(0 0 0)", "red", null, 1]) assert.ok(!isColor(bad), String(bad));
});
