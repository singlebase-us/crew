import assert from "node:assert/strict";
import test from "node:test";

import { focusBeforeCollapse } from "./asideFocus.ts";

test("sidebar search and staff row focus moves to content before collapsing", () => {
  assert.equal(focusBeforeCollapse(true, { id: "search", inAside: true, onHandle: false }), "content");
  assert.equal(focusBeforeCollapse(true, { id: "", inAside: true, onHandle: false }), "content");
});

test("sidebar resize handle focus moves to content before collapsing", () => {
  assert.equal(focusBeforeCollapse(true, { id: "", inAside: false, onHandle: true }), "content");
});

test("sidebar toggle focus is handed to the replacement toggle", () => {
  assert.equal(focusBeforeCollapse(true, { id: "aside-toggle", inAside: true, onHandle: false }), "toggle");
});

test("the toggle focus follows its replacement while expanding", () => {
  assert.equal(focusBeforeCollapse(false, { id: "aside-toggle", inAside: false, onHandle: false }), "toggle");
});

test("content focus and an unfocused state do not move focus", () => {
  assert.equal(focusBeforeCollapse(true, { id: "main", inAside: false, onHandle: false }), "keep");
  assert.equal(focusBeforeCollapse(false, { id: "main", inAside: false, onHandle: false }), "keep");
  assert.equal(focusBeforeCollapse(true, null), "keep");
});
