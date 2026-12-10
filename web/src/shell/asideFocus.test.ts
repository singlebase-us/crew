import assert from "node:assert/strict";
import test from "node:test";

import { focusBeforeCollapse } from "./asideFocus.ts";

test("sidebar search and staff row focus moves to content before collapsing", () => {
  assert.equal(focusBeforeCollapse(true, { id: "search", inPanel: true, onHandle: false }), "content");
  assert.equal(focusBeforeCollapse(true, { id: "", inPanel: true, onHandle: false }), "content");
});

test("sidebar resize handle focus moves to content before collapsing", () => {
  assert.equal(focusBeforeCollapse(true, { id: "", inPanel: false, onHandle: true }), "content");
});

test("sidebar toggle focus is handed to the replacement toggle", () => {
  assert.equal(focusBeforeCollapse(true, { id: "aside-toggle", inPanel: true, onHandle: false }), "toggle");
});

test("the toggle focus follows its replacement while expanding", () => {
  assert.equal(focusBeforeCollapse(false, { id: "aside-toggle", inPanel: false, onHandle: false }), "toggle");
});

test("content focus and an unfocused state do not move focus", () => {
  assert.equal(focusBeforeCollapse(true, { id: "main", inPanel: false, onHandle: false }), "keep");
  assert.equal(focusBeforeCollapse(false, { id: "main", inPanel: false, onHandle: false }), "keep");
  assert.equal(focusBeforeCollapse(true, null), "keep");
});

test("right rail row and resize handle focus moves to content before collapsing", () => {
  assert.equal(focusBeforeCollapse(true, { id: "", inPanel: true, onHandle: false }, "rail-toggle"), "content");
  assert.equal(focusBeforeCollapse(true, { id: "", inPanel: false, onHandle: true }, "rail-toggle"), "content");
  assert.equal(focusBeforeCollapse(true, { id: "main", inPanel: false, onHandle: false }, "rail-toggle"), "keep");
});

test("the right rail toggle hands focus to its replacement, the sidebar toggle does not", () => {
  assert.equal(focusBeforeCollapse(true, { id: "rail-toggle", inPanel: true, onHandle: false }, "rail-toggle"), "toggle");
  assert.equal(focusBeforeCollapse(false, { id: "rail-toggle", inPanel: false, onHandle: false }, "rail-toggle"), "toggle");
  assert.equal(focusBeforeCollapse(true, { id: "aside-toggle", inPanel: false, onHandle: false }, "rail-toggle"), "keep");
});

test("a pointer click on a rail button hands focus to the content instead of leaving a focus ring", () => {
  for (const id of ["rail-toggle", "rail-branch"]) {
    assert.equal(focusBeforeCollapse(true, { id, inPanel: true, onHandle: false }, ["rail-toggle", "rail-branch"], true), "content");
    assert.equal(focusBeforeCollapse(false, { id, inPanel: false, onHandle: false }, ["rail-toggle", "rail-branch"], true), "content");
  }
});

test("a keyboard press on the rail branch button follows the replacement toggle", () => {
  assert.equal(focusBeforeCollapse(true, { id: "rail-branch", inPanel: true, onHandle: false }, ["rail-toggle", "rail-branch"], false), "toggle");
});
