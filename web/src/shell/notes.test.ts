import assert from "node:assert/strict";
import { test } from "node:test";
import { parseNotes, httpsUrl, releaseNotesView } from "./notes.ts";

test("notes parse headings, lists, continuation and inline markup", () => {
  assert.deepEqual(parseNotes("### Added\n- Use `crew` and **care**\n  continued\n- [site](https://example.com)"), [
    { type: "heading", content: [{ type: "text", text: "Added" }] },
    { type: "list", items: [[{ type: "text", text: "Use " }, { type: "code", text: "crew" }, { type: "text", text: " and " }, { type: "strong", text: "care" }, { type: "text", text: " continued" }], [{ type: "link", text: "site", href: "https://example.com" }]] },
  ]);
});
test("unsafe links, images and HTML remain text", () => {
  for (const text of ["[x](javascript:alert)", "[x](file:///tmp/x)", "[x](http://example.com)", "![x](https://example.com)", "<b>hello</b>"]) {
    assert.deepEqual(parseNotes(text), [{ type: "paragraph", content: [{ type: "text", text }] }]);
  }
  assert.equal(httpsUrl("https://example.com"), "https://example.com");
  assert.equal(httpsUrl("https://"), null);
});
test("empty notes and upgrade-only notes are retained", () => {
  assert.deepEqual(parseNotes("\n"), []);
  assert.deepEqual(parseNotes("### Upgrade notes"), [{ type: "heading", content: [{ type: "text", text: "Upgrade notes" }] }]);
});

test("soft line breaks are spaces in paragraphs and list items", () => {
  assert.deepEqual(parseNotes("one\ntwo\n\n- first\n  second"), [
    { type: "paragraph", content: [{ type: "text", text: "one two" }] },
    { type: "list", items: [[{ type: "text", text: "first second" }]] },
  ]);
});
test("links accept one balanced pair of parentheses", () => {
  assert.deepEqual(parseNotes("[x](https://example.com/a_(b)_c)"), [{ type: "paragraph", content: [{ type: "link", text: "x", href: "https://example.com/a_(b)_c" }] }]);
});
test("https URLs require the literal lowercase scheme", () => {
  for (const value of ["http://example.com", "HTTPS://example.com", "javascript:https://x", "https://"]) assert.equal(httpsUrl(value), null);
  assert.equal(httpsUrl("https://example.com"), "https://example.com");
});
test("release notes choose newer content, a safe fallback, or nothing", () => {
  const base = { current: "1", latest: "2", newer: true, notes: null, notes_url: null };
  assert.deepEqual(releaseNotesView(null), { kind: "none" });
  assert.deepEqual(releaseNotesView({ ...base, newer: false, notes: "text", notes_url: "https://example.com" }), { kind: "none" });
  assert.deepEqual(releaseNotesView(base), { kind: "none" });
  assert.deepEqual(releaseNotesView({ ...base, notes: " \n\t" }), { kind: "none" });
  assert.deepEqual(releaseNotesView({ ...base, notes: " \n\t", notes_url: "https://example.com" }), { kind: "link", href: "https://example.com" });
  assert.deepEqual(releaseNotesView({ ...base, notes_url: "http://example.com" }), { kind: "none" });
  assert.deepEqual(releaseNotesView({ ...base, notes_url: "https://example.com" }), { kind: "link", href: "https://example.com" });
  assert.deepEqual(releaseNotesView({ ...base, notes: "text", notes_url: "https://example.com" }), { kind: "notes", blocks: [{ type: "paragraph", content: [{ type: "text", text: "text" }] }] });
});
