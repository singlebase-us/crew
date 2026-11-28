// 预装主题与 VS Code 主题 → xterm 的转换：缺键按 VS Code 的回退顺序取，坏值不进主题。

import assert from "node:assert/strict";
import { readdirSync, readFileSync } from "node:fs";
import { test } from "node:test";
import { DEFAULT_SETTINGS } from "./settings.ts";
import { ANSI_KEYS, CREW_DARK, CREW_LIGHT, resolveTheme, THEMES, toXtermTheme, vsAnsiKey } from "./themes.ts";

const HEX = /^#[0-9a-fA-F]{6}([0-9a-fA-F]{2})?$/;
const DIR = new URL("./themes/", import.meta.url);

test("every file in themes/ is preinstalled once, with name, type, $source and license", () => {
  const files = readdirSync(DIR)
    .filter((name) => name.endsWith(".json"))
    .map((name) => name.slice(0, -5))
    .sort();
  assert.deepEqual([...THEMES.map((entry) => entry.id)].sort(), files);
  for (const id of files) {
    const file = JSON.parse(readFileSync(new URL(`${id}.json`, DIR), "utf8")) as Record<string, unknown>;
    assert.equal(typeof file["name"], "string", id);
    assert.ok(file["type"] === "dark" || file["type"] === "light", id);
    assert.match(String(file["$source"]), /^https:\/\/github\.com\/[^/]+\/[^/]+\/blob\/[0-9a-f]{40}\//, id);
    assert.equal(file["license"], "MIT", id);
  }
});

test("every preinstalled theme resolves all 16 ANSI colours plus the base colours", () => {
  for (const theme of THEMES) {
    for (const k of [...ANSI_KEYS, "background", "foreground", "cursor", "cursorAccent", "selectionBackground"] as const) {
      assert.match(theme.colors[k] ?? "", HEX, `${theme.id}.${k}`);
    }
  }
});

test("vsAnsiKey names the VS Code terminal colour keys", () => {
  assert.equal(vsAnsiKey("black"), "terminal.ansiBlack");
  assert.equal(vsAnsiKey("brightMagenta"), "terminal.ansiBrightMagenta");
});

test("toXtermTheme copies every terminal key of a complete theme", () => {
  const colors: Record<string, string> = {
    "terminal.background": "#101010",
    "terminal.foreground": "#f0f0f0",
    "terminalCursor.foreground": "#ff0000",
    "terminalCursor.background": "#00ff00",
    "terminal.selectionBackground": "#0000ff80",
  };
  ANSI_KEYS.forEach((key, index) => {
    colors[vsAnsiKey(key)] = `#0000${index.toString(16).padStart(2, "0")}`;
  });
  const expected: Record<string, string> = {
    background: "#101010",
    foreground: "#f0f0f0",
    cursor: "#ff0000",
    cursorAccent: "#00ff00",
    selectionBackground: "#0000ff80",
  };
  ANSI_KEYS.forEach((key, index) => {
    expected[key] = `#0000${index.toString(16).padStart(2, "0")}`;
  });
  assert.deepEqual(toXtermTheme({ name: "x", type: "dark", colors }), expected);
});

test("toXtermTheme falls back like VS Code: panel/editor background, foreground cursor, editor selection", () => {
  const got = toXtermTheme({
    type: "dark",
    colors: { "panel.background": "#1f1d2e", "editor.background": "#191724", "terminal.foreground": "#e0def4", "editor.selectionBackground": "#44475A" },
  });
  assert.equal(got.background, "#1f1d2e");
  assert.equal(got.cursor, "#e0def4");
  assert.equal(got.cursorAccent, "#1f1d2e");
  assert.equal(got.selectionBackground, "#44475A");
  assert.equal(toXtermTheme({ type: "dark", colors: { "editor.background": "#002B36" } }).background, "#002B36");
});

test("toXtermTheme fills missing keys with VS Code's defaults for the theme type", () => {
  const dark = toXtermTheme({ type: "dark", colors: { "terminal.ansiRed": "#ff5555" } });
  assert.equal(dark.background, "#1E1E1E");
  assert.equal(dark.foreground, "#CCCCCC");
  assert.equal(dark.selectionBackground, "#264F78");
  assert.equal(dark.red, "#ff5555");
  assert.equal(dark.green, CREW_DARK.colors.green);
  assert.equal(dark.brightWhite, CREW_DARK.colors.brightWhite);
  const light = toXtermTheme({ type: "light" });
  assert.equal(light.background, "#FFFFFF");
  assert.equal(light.foreground, "#333333");
  assert.equal(light.green, CREW_LIGHT.colors.green);
  assert.equal(toXtermTheme({}).background, "#1E1E1E", "no type counts as dark");
});

test("toXtermTheme ignores values that are not colours", () => {
  const got = toXtermTheme({
    type: "light",
    colors: { "terminal.background": "red", "panel.background": 12, "editor.background": "#abc", "terminal.ansiBlue": "url(x)" },
  });
  assert.equal(got.background, "#abc");
  assert.equal(got.blue, CREW_LIGHT.colors.blue);
  assert.deepEqual(toXtermTheme({ type: "dark", colors: [] }), toXtermTheme({ type: "dark" }));
});

test("following the interface picks the preferred dark or light theme", () => {
  const choice = { ...DEFAULT_SETTINGS, preferredDarkColorTheme: "rose-pine", preferredLightColorTheme: "solarized-light" };
  assert.equal(resolveTheme(DEFAULT_SETTINGS, "light"), CREW_LIGHT);
  assert.equal(resolveTheme(DEFAULT_SETTINGS, "dark"), CREW_DARK);
  assert.equal(resolveTheme(choice, "dark").name, "Rosé Pine");
  assert.equal(resolveTheme(choice, "light").name, "Solarized Light");
});

test("a fixed colour theme ignores the interface; unknown ids fall back to crew's", () => {
  const fixed = { ...DEFAULT_SETTINGS, autoDetectColorScheme: false, colorTheme: "dracula" };
  assert.equal(resolveTheme(fixed, "light").name, "Dracula");
  assert.equal(resolveTheme({ ...fixed, colorTheme: "gone" }, "light"), CREW_DARK);
  assert.equal(resolveTheme({ ...DEFAULT_SETTINGS, preferredLightColorTheme: "gone" }, "light"), CREW_LIGHT);
});
