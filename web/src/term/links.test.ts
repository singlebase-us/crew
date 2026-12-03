// 终端里的链接：只开 http / https，按 VS Code 的修饰键习惯单击才开。

import assert from "node:assert/strict";
import { test } from "node:test";
import { linkModifierLabel, linkToOpen, openableUrl, opensLink, type ClickMods } from "./links.ts";

test("openableUrl keeps only absolute http and https links", () => {
  assert.equal(openableUrl("https://example.com/a?b=1#c"), "https://example.com/a?b=1#c");
  assert.equal(openableUrl("HTTP://Example.COM"), "http://example.com/");
  assert.equal(openableUrl("  http://127.0.0.1:5173/  "), "http://127.0.0.1:5173/");
  assert.equal(openableUrl("https://example.com/a b"), "https://example.com/a%20b");
  for (const bad of [
    "file:///etc/passwd",
    "javascript:alert(1)",
    "JavaScript:alert(1)",
    "data:text/html,<b>x</b>",
    "vscode://file/x",
    "ftp://example.com/",
    "mailto:a@example.com",
    "//example.com/",
    "/relative/path",
    "example.com",
    "",
    "http://",
  ]) {
    assert.equal(openableUrl(bad), null, bad);
  }
});

const click = (mods: Partial<ClickMods> = {}): ClickMods => ({
  ctrlKey: false,
  metaKey: false,
  altKey: false,
  shiftKey: false,
  ...mods,
});

test("opensLink follows VS Code: Ctrl+click, Cmd+click on macOS, a plain click selects", () => {
  assert.equal(opensLink(click({ ctrlKey: true }), false), true);
  assert.equal(opensLink(click(), false), false);
  assert.equal(opensLink(click({ metaKey: true }), false), false);
  assert.equal(opensLink(click({ ctrlKey: true, shiftKey: true }), false), false);
  assert.equal(opensLink(click({ ctrlKey: true, altKey: true }), false), false);
  assert.equal(opensLink(click({ metaKey: true }), true), true);
  assert.equal(opensLink(click({ ctrlKey: true }), true), false);
  assert.equal(opensLink(click(), true), false);
  assert.equal(linkModifierLabel(false), "Ctrl");
  assert.equal(linkModifierLabel(true), "Cmd");
});

test("linkToOpen opens only a modifier click on an http(s) link", () => {
  const ctrl = { ctrlKey: true, metaKey: false, altKey: false, shiftKey: false };
  const plain = { ctrlKey: false, metaKey: false, altKey: false, shiftKey: false };
  // 纯文本里认出来的地址和 OSC 8 链接一样：Ctrl+单击打开，普通单击不开（留给选文字）。
  assert.equal(linkToOpen(ctrl, "https://example.com/a?b=1", false), "https://example.com/a?b=1");
  assert.equal(linkToOpen(plain, "https://example.com/", false), null);
  // WSL 里的 localhost 地址照样交给（Windows 的）浏览器。
  assert.equal(linkToOpen(ctrl, "http://localhost:5173/app.html", false), "http://localhost:5173/app.html");
  // 只开 http / https。
  assert.equal(linkToOpen(ctrl, "file:///etc/passwd", false), null);
  assert.equal(linkToOpen(ctrl, "javascript:alert(1)", false), null);
  // macOS 是 Cmd。
  assert.equal(linkToOpen({ ...plain, metaKey: true }, "https://example.com/", true), "https://example.com/");
  assert.equal(linkToOpen(ctrl, "https://example.com/", true), null);
});
