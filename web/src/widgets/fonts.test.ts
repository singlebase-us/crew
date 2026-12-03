import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { test } from "node:test";
import {
  DEFAULT_TERM_STACK,
  DEFAULT_UI_STACK,
  familiesOf,
  filterFonts,
  fontStack,
  isFamilyName,
  migrateFontList,
  parseZoom,
  quoteFamily,
  stepZoom,
  ZOOM_STEPS,
} from "./fonts.ts";

test("the interface default stack is the one app.css uses", () => {
  const css = readFileSync(new URL("../app.css", import.meta.url), "utf8");
  assert.ok(css.includes(`--ui: ${DEFAULT_UI_STACK};`), "app.css --ui changed: update DEFAULT_UI_STACK");
});

test("a chosen font goes in front of the hidden fallback stack", () => {
  assert.equal(fontStack("", "serif"), "serif");
  assert.equal(fontStack("Cascadia Mono", "monospace"), '"Cascadia Mono", monospace');
  assert.equal(quoteFamily('A "B" \\C'), '"A \\"B\\" \\\\C"');
});

test("only a single plain family name is accepted", () => {
  assert.equal(isFamilyName("JetBrains Mono"), true);
  assert.equal(isFamilyName("'Fira Code', monospace"), false);
  assert.equal(isFamilyName(" padded"), false);
  assert.equal(isFamilyName(3), false);
});

test("an old terminal font list migrates to the first installed family, else Default", () => {
  const installed = ["Consolas", "JetBrains Mono"];
  assert.deepEqual(familiesOf("'Fira Code', \"JetBrains Mono\", monospace"), ["Fira Code", "JetBrains Mono"]);
  assert.equal(migrateFontList("'Fira Code', 'jetbrains mono', monospace", installed), "JetBrains Mono");
  assert.equal(migrateFontList("'Fira Code', monospace", installed), "");
  // A name the list spells differently but the WebView can draw stays as written (Nerd Fonts' full names).
  const renders = (name: string) => name === "JetBrainsMono Nerd Font Mono";
  assert.equal(migrateFontList("'JetBrainsMono Nerd Font Mono', monospace", installed, renders), "JetBrainsMono Nerd Font Mono");
  // The old default stack means Default, not one of its fonts.
  assert.equal(migrateFontList("'Cascadia Code', 'JetBrains Mono', 'SF Mono', Menlo, Consolas, 'DejaVu Sans Mono', monospace", installed), "");
});

test("the font filter needs every word and puts prefix matches first", () => {
  const fonts = ["Cascadia Mono", "DejaVu Sans Mono", "Monoid", "Segoe UI"];
  assert.deepEqual(filterFonts(fonts, "mono"), ["Monoid", "Cascadia Mono", "DejaVu Sans Mono"]);
  assert.deepEqual(filterFonts(fonts, "sans MONO"), ["DejaVu Sans Mono"]);
  assert.deepEqual(filterFonts(fonts, "  "), fonts);
  assert.deepEqual(filterFonts(fonts, "zzz"), []);
});

test("zoom steps stop at both ends and reset to 100%", () => {
  assert.equal(stepZoom(1, "in"), 1.1);
  assert.equal(stepZoom(1, "out"), 0.9);
  assert.equal(stepZoom(2, "in"), 2);
  assert.equal(stepZoom(0.5, "out"), 0.5);
  assert.equal(stepZoom(1.5, "reset"), 1);
  assert.equal(stepZoom(1.33, "in"), 1.1, "an unknown value steps from 100%");
  assert.equal(ZOOM_STEPS[0], 0.5);
  assert.equal(ZOOM_STEPS.at(-1), 2);
});

test("a stored zoom outside the steps reads as 100%", () => {
  assert.equal(parseZoom("1.25"), 1.25);
  assert.equal(parseZoom("1.3"), 1);
  assert.equal(parseZoom(null), 1);
  assert.equal(parseZoom("x"), 1);
});

test("the terminal default stack names CJK fonts before the monospace generic", () => {
  const families = DEFAULT_TERM_STACK.split(",").map((part) => part.trim().replace(/^'|'$/gu, ""));
  const mono = families.indexOf("monospace");
  assert.equal(mono, families.length - 1, "monospace stays last");
  for (const cjk of ["Microsoft YaHei UI", "PingFang SC", "Noto Sans CJK SC"]) {
    const at = families.indexOf(cjk);
    assert.ok(at >= 0 && at < mono, `${cjk} comes before monospace`);
  }
  // A chosen font keeps the CJK fallback behind it.
  assert.ok(fontStack("JetBrainsMono NF", DEFAULT_TERM_STACK).includes("'Microsoft YaHei UI'"));
});
