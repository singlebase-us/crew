// app.toml 的字段表与迁移计划（PLAN §4.36.9）：每个字段从自己的表和键读、坏值回默认并报出来、
// 认识的表里多出来的键只报「忽略」、迁移只写该写的、文件坏了不迁移。

import assert from "node:assert/strict";
import { test } from "node:test";
import type { AppConfigView } from "../api/appConfig.ts";
import {
  DEFAULT_SCROLLBACK,
  DEFAULT_VALUES,
  FIELDS,
  legacyTermZoom,
  opsFor,
  planMigration,
  readAppConfig,
  resolveAppConfig,
  type SettingsValues,
  type Validators,
} from "./appToml.ts";

const VALID: Validators = {
  isLang: (value) => value === "en" || value === "zh-CN",
  isThemeId: (value) =>
    ["crew-dark", "crew-light", "dracula", "rose-pine-dawn", "solarized-dark"].includes(value),
};

function view(doc: Record<string, unknown> | null, error: AppConfigView["error"] = null): AppConfigView {
  return { path: "/tmp/app.toml", revision: 1, exists: doc !== null, doc, error };
}

/** 每个键一个与默认不同的合法值。 */
const FILLED: SettingsValues = {
  "ui.lang": "zh-CN",
  "ui.theme": "dark",
  "ui.font": "Inter",
  "ui.zoom": 1.5,
  "terminal.font_family": "Fira Code",
  "terminal.font_size": 16,
  "terminal.line_height": 1.5,
  "terminal.letter_spacing": 2,
  "terminal.font_weight": "300",
  "terminal.font_weight_bold": "700",
  "terminal.cursor_style": "line",
  "terminal.cursor_blink": true,
  "terminal.scrollback": 20000,
  "terminal.gpu_acceleration": "off",
  "terminal.theme.auto_detect": false,
  "terminal.theme.dark": "dracula",
  "terminal.theme.light": "rose-pine-dawn",
  "terminal.theme.fixed": "solarized-dark",
};

const FILLED_DOC = {
  ui: { lang: "zh-CN", theme: "dark", font: "Inter", zoom: 1.5 },
  terminal: {
    font_family: "Fira Code",
    font_size: 16,
    line_height: 1.5,
    letter_spacing: 2,
    font_weight: "300",
    font_weight_bold: "700",
    cursor_style: "line",
    cursor_blink: true,
    scrollback: 20000,
    gpu_acceleration: "off",
    theme: { auto_detect: false, dark: "dracula", light: "rose-pine-dawn", fixed: "solarized-dark" },
  },
};

test("every field reads from its table and key", () => {
  const { values, problems } = readAppConfig(FILLED_DOC, VALID);
  assert.deepEqual(problems, []);
  for (const field of FIELDS) assert.deepEqual(values[field.key], FILLED[field.key], field.key);
  assert.equal(FIELDS.length, Object.keys(FILLED).length);
  // 键名就是文件里的路径：一个键一行，没有对不上表的。
  assert.deepEqual(Object.keys(DEFAULT_VALUES).sort(), FIELDS.map((field) => field.key).sort());
});

test("a value of the wrong type or out of range falls back to the default and is reported", () => {
  const doc = {
    ui: { zoom: 1.3, lang: "fr" },
    terminal: { font_size: "16", line_height: 9, cursor_blink: "yes" },
  };
  const { values, problems } = readAppConfig(doc, VALID);
  assert.equal(values["ui.zoom"], 1);
  assert.equal(values["ui.lang"], null);
  assert.equal(values["terminal.font_size"], 13);
  assert.equal(values["terminal.line_height"], 1);
  assert.equal(values["terminal.cursor_blink"], false);
  assert.deepEqual(problems, [
    { kind: "bad", key: "ui.lang", raw: "fr", used: null },
    { kind: "bad", key: "ui.zoom", raw: 1.3, used: 1 },
    { kind: "bad", key: "terminal.font_size", raw: "16", used: 13 },
    { kind: "bad", key: "terminal.line_height", raw: 9, used: 1 },
    { kind: "bad", key: "terminal.cursor_blink", raw: "yes", used: false },
  ]);
});

test("a numeric font weight reads like its string", () => {
  const { values, problems } = readAppConfig(
    { terminal: { font_weight: 700, font_weight_bold: 450 } },
    VALID,
  );
  assert.equal(values["terminal.font_weight"], "700");
  assert.equal(values["terminal.font_weight_bold"], "bold");
  assert.deepEqual(problems, [{ kind: "bad", key: "terminal.font_weight_bold", raw: 450, used: "bold" }]);
});

test("unknown keys in known tables are reported as ignored and other tables are not", () => {
  const doc = {
    ui: { lang: "en", colour: "red" },
    terminal: { font_size: 14, theme: { dark: "crew-dark", extra: true } },
    future: { whatever: 1 },
    // `[keys]` 的条目由 keymap/ 校验与报告（PLAN §4.39.5），这里不当成忽略的键。
    keys: { close_tab: "mod+alt+w", not_a_command: "f1" },
  };
  const { problems } = readAppConfig(doc, VALID);
  assert.deepEqual(problems, [
    { kind: "ignored", key: "ui.colour" },
    { kind: "ignored", key: "terminal.theme.extra" },
  ]);
});

test("a settings change becomes one set op on that key", () => {
  assert.deepEqual(opsFor({ "terminal.font_size": 14 }), [
    { op: "set", path: ["terminal", "font_size"], value: 14 },
  ]);
  assert.deepEqual(opsFor({ "terminal.theme.auto_detect": true, "ui.font": "Inter" }), [
    { op: "set", path: ["ui", "font"], value: "Inter" },
    { op: "set", path: ["terminal", "theme", "auto_detect"], value: true },
  ]);
});

test("choosing the system language removes ui.lang instead of writing null", () => {
  // `ui.lang: null` 是「跟随系统」：外壳拒绝 set 成 null（§4.36.3），所以只能发 remove。
  assert.deepEqual(opsFor({ "ui.lang": null }), [{ op: "remove", path: ["ui", "lang"] }]);
  assert.deepEqual(opsFor({ "ui.lang": "zh-CN" }), [
    { op: "set", path: ["ui", "lang"], value: "zh-CN" },
  ]);
});

test("migration writes only values that differ from the defaults and are missing from the file", () => {
  const plan = planMigration(view({ ui: { theme: "dark" } }), {
    "ui.theme": "dark",
    "ui.font": "Inter",
    "terminal.font_size": 13,
    "terminal.scrollback": 8000,
  });
  assert.equal(plan.mark, true);
  assert.deepEqual(plan.ops, [
    { op: "set", path: ["ui", "font"], value: "Inter" },
    { op: "set", path: ["terminal", "scrollback"], value: 8000 },
  ]);
});

test("migration waits for a file that parses", () => {
  const plan = planMigration(view(null, { line: 3, column: 2, message: "expected a value" }), {
    "ui.font": "Inter",
  });
  assert.deepEqual(plan, { ops: [], mark: false });
});

test("terminal zoom moves out of crew-term into its own key", () => {
  const cookie = encodeURIComponent(JSON.stringify({ fontSize: 16, zoom: 2 }));
  assert.equal(legacyTermZoom(cookie), 2);
  assert.equal(legacyTermZoom(encodeURIComponent(JSON.stringify({ fontSize: 16 }))), null);
  assert.equal(legacyTermZoom(encodeURIComponent(JSON.stringify({ zoom: 0 }))), null);
  assert.equal(legacyTermZoom("%E0%A4%A"), null);
  assert.equal(legacyTermZoom(null), null);
});

test("a negative or non-integer scrollback falls back to 5000 and large values are kept", () => {
  const { values, problems } = readAppConfig(
    { terminal: { scrollback: -1 } },
    VALID,
  );
  assert.equal(values["terminal.scrollback"], DEFAULT_SCROLLBACK);
  assert.deepEqual(problems, [{ kind: "bad", key: "terminal.scrollback", raw: -1, used: 5000 }]);
  assert.equal(readAppConfig({ terminal: { scrollback: 2.5 } }, VALID).values["terminal.scrollback"], 5000);
  assert.equal(readAppConfig({ terminal: { scrollback: 100000 } }, VALID).values["terminal.scrollback"], 100000);
  assert.equal(readAppConfig({ terminal: { scrollback: 0 } }, VALID).values["terminal.scrollback"], 0);
});

test("choosing system on the settings page writes theme system", () => {
  assert.deepEqual(opsFor({ "ui.theme": "system" }), [
    { op: "set", path: ["ui", "theme"], value: "system" },
  ]);
});

test("a broken file keeps the last good values while running and uses defaults at start", () => {
  const good = readAppConfig(FILLED_DOC, VALID);
  const broken = view(null, { line: 1, column: 1, message: "expected an equals" });
  assert.deepEqual(resolveAppConfig(broken, good, VALID).values, FILLED);
  assert.deepEqual(resolveAppConfig(broken, null, VALID).values, DEFAULT_VALUES);
  // 都没有问题时以文件为准。
  assert.deepEqual(resolveAppConfig(view({ ui: { theme: "light" } }), good, VALID).values["ui.theme"], "light");
});

test("gpu_acceleration takes auto, on or off and falls back to auto", () => {
  assert.equal(readAppConfig({ terminal: { gpu_acceleration: "on" } }, VALID).values["terminal.gpu_acceleration"], "on");
  const { values, problems } = readAppConfig({ terminal: { gpu_acceleration: "webgl" } }, VALID);
  assert.equal(values["terminal.gpu_acceleration"], "auto");
  assert.deepEqual(problems, [{ kind: "bad", key: "terminal.gpu_acceleration", raw: "webgl", used: "auto" }]);
  assert.equal(readAppConfig({}, VALID).values["terminal.gpu_acceleration"], "auto");
});
