import assert from "node:assert/strict";
import { test } from "node:test";
import { instanceSuffix, rootLabel, ROOT_PATH_MAX, shownInstance, shownName, shownNote, shownTerminal, spokenName, staffOfInstanceName, tidyPath } from "./naming.ts";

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

test("shownTerminal uses the crew.staff label when the terminal has no name", () => {
  // 前台 `crew run fe-dev` 跑在 Commander 的终端里：hc 不能改终端名，只有 label。
  const titles = new Map([["fe-dev", "前端工程师"]]);
  assert.deepEqual(shownTerminal({ instance: null, staff: "fe-dev" }, ["fe-dev"], titles), {
    main: "前端工程师",
    suffix: "",
    titled: true,
  });
});

test("shownTerminal falls back to the staff name when the profile has no title", () => {
  const titles = new Map([["fe-dev", ""]]);
  assert.deepEqual(shownTerminal({ instance: null, staff: "fe-dev" }, ["fe-dev"], titles), {
    main: "fe-dev",
    suffix: "",
    titled: false,
  });
});

test("shownTerminal keeps the terminal name when the label is missing", () => {
  // 终端有名字、也没有 label：照旧按实例名推员工。
  const titles = new Map([["senior-fe", "高级前端工程师"]]);
  assert.deepEqual(shownTerminal({ instance: "senior-fe-term-view", staff: null }, ["senior-fe"], titles), {
    main: "高级前端工程师",
    suffix: "term-view",
    titled: true,
  });
  // 既没有名字也没有 label：什么都不知道。
  assert.deepEqual(shownTerminal({ instance: null, staff: null }, ["senior-fe"], titles), {
    main: null,
    suffix: "",
    titled: false,
  });
});

test("shownNote puts the staff name after the title when the terminal has no name", () => {
  const titles = new Map([["fe-dev", "前端工程师"]]);
  const names = { instance: null, staff: "fe-dev" };
  const shown = shownTerminal(names, ["fe-dev"], titles);
  assert.equal(shownNote(shown, names), "fe-dev");
});

test("shownNote keeps the instance suffix when there is one", () => {
  const titles = new Map([["senior-fe", "高级前端工程师"]]);
  const names = { instance: "senior-fe-term-view", staff: "senior-fe" };
  assert.equal(shownNote(shownTerminal(names, ["senior-fe"], titles), names), "term-view");
});

test("shownNote does not repeat the staff name when it is the main name", () => {
  const titles = new Map([["fe-dev", ""]]);
  const names = { instance: null, staff: "fe-dev" };
  assert.equal(shownNote(shownTerminal(names, ["fe-dev"], titles), names), "");
  assert.equal(shownNote(shownTerminal({ instance: null, staff: null }, [], titles), { instance: null, staff: null }), "");
});

test("tidyPath shortens the home directory and trims the trailing slash", () => {
  assert.equal(tidyPath("/home/u/pcxx/ezjoin-platform/"), "~/pcxx/ezjoin-platform");
  assert.equal(tidyPath("/Users/u/app"), "~/app");
  assert.equal(tidyPath("/root/srv"), "~/srv");
  assert.equal(tidyPath("C:\\Users\\u\\app"), "~\\app");
  // 不是家目录的一律照原样（这里没有 `$HOME`，不做更多猜测）。
  assert.equal(tidyPath("/srv/pcxx/app"), "/srv/pcxx/app");
  assert.equal(tidyPath("/home/u/"), "~");
});

test("tidyPath keeps the head and the tail of a long path", () => {
  const long = "/home/u/" + "a".repeat(30) + "/" + "b".repeat(30) + "/ezjoin-platform";
  const shown = tidyPath(long);
  assert.ok([...shown].length <= ROOT_PATH_MAX);
  assert.ok(shown.startsWith("~/"));
  assert.ok(shown.endsWith("ezjoin-platform"));
  assert.ok(shown.includes("…"));
});

test("rootLabel joins the title and the directory, and degrades while either is missing", () => {
  assert.equal(rootLabel("项目经理", "/home/u/pcxx/ezjoin-platform"), "项目经理 · ~/pcxx/ezjoin-platform");
  assert.equal(rootLabel("项目经理", null), "项目经理");
  assert.equal(rootLabel(null, "/home/u/app"), "~/app");
  assert.equal(rootLabel(null, null), null);
  assert.equal(rootLabel("  ", "  "), null);
});
