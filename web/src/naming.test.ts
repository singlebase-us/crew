import assert from "node:assert/strict";
import { test } from "node:test";
import { instanceSuffix, shownInstance, shownName, spokenName, staffOfInstanceName } from "./naming.ts";

test("shownName leads with the title and keeps the instance suffix", () => {
  const shown = shownName({ title: "高级前端工程师", staff: "senior-fe", instance: "senior-fe-term-view" });
  assert.deepEqual(shown, { main: "高级前端工程师", suffix: "term-view", titled: true });
  assert.equal(spokenName(shown), "高级前端工程师 (term-view)");
});

test("shownName falls back to the staff name, then to the instance name", () => {
  assert.deepEqual(shownName({ title: null, staff: "fe-dev", instance: "fe-dev-crew" }), {
    main: "fe-dev",
    suffix: "crew",
    titled: false,
  });
  assert.deepEqual(shownName({ title: "  ", staff: "fe-dev", instance: "fe-dev" }), {
    main: "fe-dev",
    suffix: "",
    titled: false,
  });
  assert.deepEqual(shownName({ title: undefined, staff: null, instance: "scratch" }), {
    main: "scratch",
    suffix: "",
    titled: false,
  });
});

test("shownName never invents a name: nothing known gives null", () => {
  const shown = shownName({ title: null, staff: null, instance: null });
  assert.deepEqual(shown, { main: null, suffix: "", titled: false });
  assert.equal(spokenName(shown), null);
});

test("instanceSuffix keeps a name that does not start with the staff name", () => {
  assert.equal(instanceSuffix("fe-dev", "review-2"), "review-2");
  assert.equal(instanceSuffix("fe-dev", "fe-dev"), "");
  assert.equal(instanceSuffix(null, "fe-dev-crew"), "");
});

test("staffOfInstanceName picks the longest matching staff name", () => {
  const staff = ["fe", "fe-dev", "fe-dev-2"];
  assert.equal(staffOfInstanceName("fe-dev-2-web-settings", staff), "fe-dev-2");
  assert.equal(staffOfInstanceName("fe-dev", staff), "fe-dev");
  assert.equal(staffOfInstanceName("federation", staff), null);
  assert.equal(staffOfInstanceName(null, staff), null);
});

test("shownInstance resolves the title through the instance name", () => {
  const titles = new Map([["senior-fe", "高级前端工程师"], ["fe-dev", ""]]);
  const names = ["senior-fe", "fe-dev"];
  assert.deepEqual(shownInstance("senior-fe-term-view", names, titles), {
    main: "高级前端工程师",
    suffix: "term-view",
    titled: true,
  });
  assert.deepEqual(shownInstance("fe-dev-crew", names, titles), { main: "fe-dev", suffix: "crew", titled: false });
  assert.deepEqual(shownInstance("scratch", names, titles), { main: "scratch", suffix: "", titled: false });
  assert.deepEqual(shownInstance(null, names, titles), { main: null, suffix: "", titled: false });
});
