import assert from "node:assert/strict";
import { test } from "node:test";
import { dirName, dirNameFull, instanceNote, instanceSuffix, rootLabel, rootName, ROOT_PATH_MAX, shownInstance, shownName, shownNote, shownTerminal, spokenName, staffOfInstanceName } from "./naming.ts";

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

test("instanceSuffix only takes the part that belongs to that staff instance", () => {
  assert.equal(instanceSuffix("fe-dev", "fe-dev-crew"), "crew");
  assert.equal(instanceSuffix("fe-dev", "fe-dev"), "");
  assert.equal(instanceSuffix("fe-dev", "review-2"), "", "名字不是这个员工的实例名");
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

test("shownTerminal lets a renamed instance lead with its display name", () => {
  const shown = shownTerminal({ instance: "fe-dev-crew", staff: "fe-dev", alias: "构建日志" }, ["fe-dev"], new Map());
  assert.deepEqual(shown, { main: "构建日志", suffix: "", titled: true });
  assert.equal(spokenName(shown), "构建日志", "显示名替代整个实例后缀");
});

test("shownTerminal ignores a blank display name and keeps the instance suffix", () => {
  const shown = shownTerminal({ instance: "fe-dev-crew", staff: null, alias: "   " }, ["fe-dev"], new Map());
  assert.deepEqual(shown, { main: "fe-dev", suffix: "crew", titled: false });
});

test("a display name does not change which staff the instance belongs to", () => {
  const titles = new Map([["fe-dev", "前端工程师"]]);
  assert.equal(shownTerminal({ instance: "fe-dev-crew", staff: null, alias: "构建日志" }, ["fe-dev"], titles).main, "构建日志");
  assert.equal(shownTerminal({ instance: "fe-dev-crew", staff: null }, ["fe-dev"], titles).main, "前端工程师");
});

test("shownNote puts the staff name after a display name", () => {
  const names = { instance: null, staff: "fe-dev", alias: "构建日志" };
  assert.equal(shownNote(shownTerminal(names, ["fe-dev"], new Map()), names), "fe-dev");
});

test("dirName keeps only the last segment, with or without a trailing slash", () => {
  assert.equal(dirName("/home/u/pcxx/ezjoin-platform/"), "ezjoin-platform");
  assert.equal(dirName("/home/p3g4s"), "p3g4s");
  assert.equal(dirName("/home/u/"), "u");
  assert.equal(dirName("C:\\Users\\u\\app"), "app");
  assert.equal(dirName("ezjoin-platform"), "ezjoin-platform");
  // 根与 Windows 盘符根没有最后一段，原样显示。
  assert.equal(dirName("/"), "/");
  assert.equal(dirName("C:\\"), "C:\\");
  assert.equal(dirName("  "), null);
});

test("dirName elides the middle of a very long name", () => {
  const shown = dirName("/home/u/" + "a".repeat(60) + "-ezjoin-platform");
  assert.ok(shown !== null && [...shown].length <= ROOT_PATH_MAX);
  assert.ok(shown.endsWith("ezjoin-platform"));
  assert.ok(shown.includes("…"));
});

test("dirNameFull keeps the whole last segment for the sidebar group head", () => {
  // 用户 2026-12-08：组头要完整显示 `title · 目录`，目录不再中间省略（放不下由界面折行）。
  const long = "a".repeat(60) + "-ezjoin-platform";
  assert.equal(dirNameFull(`/home/u/${long}/`), long);
  assert.equal(dirNameFull("/home/p3g4s"), "p3g4s");
  assert.equal(dirNameFull("C:\\"), "C:\\");
  assert.equal(dirNameFull("  "), null);
  assert.equal(rootLabel("项目经理", `/home/u/${long}`, { fullDir: true }), `项目经理 · ${long}`);
  assert.equal(rootLabel("项目经理", `/home/u/${long}`), `项目经理 · ${dirName(`/home/u/${long}`)}`);
});

test("rootLabel joins the title and the directory, and degrades while either is missing", () => {
  assert.equal(rootLabel("项目经理", "/home/u/pcxx/ezjoin-platform"), "项目经理 · ezjoin-platform");
  assert.equal(rootLabel("项目经理", null), "项目经理");
  assert.equal(rootLabel(null, "/home/u/app"), "app");
  assert.equal(rootLabel(null, "/home/p3g4s"), "p3g4s");
  assert.equal(rootLabel(null, "/"), "/");
  assert.equal(rootLabel(null, null), null);
  assert.equal(rootLabel("  ", "  "), null);
});

test("rootName keeps the terminal name when the staff has no title", () => {
  // 评审 P2：根节点的终端名不是员工名（`owner === null`）时，左栏曾经只剩目录 / 「（未命名）」，
  // 协作图却是 `commander`。两边都用这个函数，所以两种显示一致。
  assert.equal(rootName(undefined, "commander", "/home/u/pcxx/ezjoin-platform"), "commander · ezjoin-platform");
  assert.equal(rootName(null, "commander", "/home/p3g4s"), "commander · p3g4s");
  assert.equal(rootName(undefined, "commander", null), "commander");
  // 员工 title 优先于终端名。
  assert.equal(rootName("项目经理", "commander", "/home/u/app"), "项目经理 · app");
  // 两者都没有才只剩目录；目录也没有就是 `null`（界面显示「（未命名）」）。
  assert.equal(rootName(undefined, null, "/home/u/app"), "app");
  assert.equal(rootName(undefined, null, null), null);
  assert.equal(rootName("  ", "  ", "  "), null);
});

test("an instance row shows what it is doing in place of the instance suffix", () => {
  const shown = shownName({ title: "高级前端", staff: "senior-fe", instance: "senior-fe-split-frontend" });
  const names = { instance: "senior-fe-split-frontend", staff: "senior-fe" };
  assert.deepEqual(instanceNote(shown, names, "设置: 界面字体与缩放"), { text: "设置: 界面字体与缩放", doing: true });
  assert.deepEqual(instanceNote(shown, names, null), { text: "split-frontend", doing: false });
  assert.deepEqual(instanceNote(shown, names, ""), { text: "split-frontend", doing: false });
});

test("a web shell running a staff member is named after the staff, not the shell", () => {
  // 前台 `crew run` 给网页 shell 打上 `crew.staff`：终端名仍是 `shell-1`，但它不是这个员工的实例名，
  // 主名按 title、后缀为空（用户 2026-12-03：在网页 shell 里启动员工后左栏别显示 shell 的名字）。
  const titles = new Map([["fe-dev", "前端工程师"]]);
  const names = { instance: "shell-1", staff: "fe-dev" };
  const shown = shownTerminal(names, ["fe-dev"], titles);
  assert.deepEqual(shown, { main: "前端工程师", suffix: "", titled: true });
  assert.equal(spokenName(shown), "前端工程师");
  assert.equal(shownNote(shown, names), "", "后缀不是员工名里的那一段就不显示");
  assert.deepEqual(instanceNote(shown, names, "改左栏"), { text: "改左栏", doing: true });
});
