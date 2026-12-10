// worktree 改动的「状态 → 显示」（crew-rs#327，ADR 0011 §3.1 / §3.10 / §3.11）。组件只是把这些结果画出来。

import assert from "node:assert/strict";
import { test } from "node:test";

import type { ChangeFile, ChangesDetail, ChangesList, ChangesSummary, FileDiff } from "../api/types.ts";
import { fillText, selectPlural, type Msg, type Params } from "../i18n/core.ts";
import {
  agoOf,
  badgeSentence,
  isExpanded,
  largeDiff,
  setAll,
  changedInstances,
  diffLines,
  diffNotice,
  fileGroups,
  fileKey,
  fileStatus,
  hunkHeader,
  imageKind,
  imageSides,
  lineCounts,
  lineTotals,
  totalsNotes,
  listedPaths,
  railView,
  sizeParts,
  splitPath,
  summaryBadge,
  type Load,
} from "./model.ts";

const t = (msg: Msg, params?: Params) => fillText(selectPlural(msg, typeof params?.["n"] === "number" ? params["n"] : undefined), params);

function summary(over: Partial<ChangesSummary> = {}): ChangesSummary {
  return {
    address: "m2",
    name: "fe-dev-sidebar",
    branch: "feat/sidebar",
    cwd: "/w/sidebar",
    kind: "worktree",
    state: "ok",
    files: 0,
    reason: null,
    ...over,
  };
}

function file(over: Partial<ChangeFile> = {}): ChangeFile {
  return { path: "a.txt", orig_path: null, x: ".", y: "M", staged: false, additions: 1, deletions: 0, binary: false, ...over };
}

test("summaryBadge is the uncommitted file count and hides zero", () => {
  assert.equal(summaryBadge(summary()), null);
  assert.equal(summaryBadge(undefined), null);
  assert.equal(summaryBadge(summary({ files: 4 })), 4);
  assert.equal(summaryBadge(summary({ state: "unborn", files: 2 })), 2);
});

test("summaryBadge draws nothing when the numbers cannot be trusted", () => {
  for (const state of ["gone", "error", "budget", "overflow", "no_git", "not_git", "other_project"] as const) {
    assert.equal(summaryBadge(summary({ state, files: 4 })), null, state);
  }
});

test("badgeSentence is a full sentence with plural forms", () => {
  assert.equal(badgeSentence(4, t), "4 uncommitted changed files");
  assert.equal(badgeSentence(1, t), "1 uncommitted changed file");
});

test("changedInstances lists only instances with a badge, most changes first", () => {
  const list: ChangesList = {
    worktrees: [
      summary({ address: "a", files: 1 }),
      summary({ address: "b" }),
      summary({ address: "c", files: 5 }),
      summary({ address: "d", state: "gone", files: 9 }),
      summary({ address: "e", files: 2 }),
    ],
  };
  assert.deepEqual(changedInstances(list).map((entry) => entry.address), ["c", "e", "a"]);
});

test("fileStatus reads the index column for staged rows and the worktree column otherwise", () => {
  assert.equal(fileStatus(file({ x: "M", y: "M", staged: true })), "M");
  assert.equal(fileStatus(file({ x: "R", y: ".", staged: true })), "R");
  assert.equal(fileStatus(file({ x: "A", y: "D", staged: false })), "D");
  assert.equal(fileStatus(file({ x: "?", y: "?" })), "??");
  // commit 里的文件只有 x。
  assert.equal(fileStatus(file({ x: "A", y: ".", staged: false })), "A");
  assert.equal(fileStatus(file({ x: "X", y: "." })), "M");
});

test("fileGroups lists unstaged first and keeps a file that is in both groups twice", () => {
  const files = [file({ path: "both", x: "M", y: "M", staged: true }), file({ path: "both" }), file({ path: "new", x: "?", y: "?" })];
  const groups = fileGroups(files);
  assert.deepEqual(groups.unstaged.map(fileKey), ["w:both", "w:new"]);
  assert.deepEqual(groups.staged.map(fileKey), ["s:both"]);
});

test("splitPath separates the directory from the file name", () => {
  assert.deepEqual(splitPath("web/src/app.css"), { dir: "web/src/", base: "app.css" });
  assert.deepEqual(splitPath("README.md"), { dir: "", base: "README.md" });
  assert.deepEqual(splitPath("inner/"), { dir: "", base: "inner/" });
});

test("agoOf picks the largest whole unit and reads a bad time as just now", () => {
  const now = Date.parse("2026-12-09T12:00:00Z");
  assert.deepEqual(agoOf("2026-12-09T11:59:30Z", now), { value: -30, unit: "second" });
  assert.deepEqual(agoOf("2026-12-09T09:00:00Z", now), { value: -3, unit: "hour" });
  assert.deepEqual(agoOf("2026-12-06T12:00:00Z", now), { value: -3, unit: "day" });
  assert.deepEqual(agoOf("not a time", now), { value: 0, unit: "second" });
});

const detail = (over: Partial<ChangesDetail> = {}): ChangesDetail => ({
  ...summary({ files: 1 }),
  project: "/p",
  worktree: "/w/sidebar",
  detached: false,
  head: "abc",
  file_list: [file()],
  files_truncated: false,
  ...over,
});

const ready = <T,>(data: T): Load<T> => ({ kind: "ready", data, stale: null });

test("railView covers no terminal, not an instance, a removed worktree and unknown numbers", () => {
  const list = ready<ChangesList>({
    worktrees: [summary({ files: 1 }), summary({ address: "gone", state: "gone", reason: "worktree removed" }), summary({ address: "busy", state: "budget" }), summary({ address: "plain", state: "not_git", reason: "not a git repository" })],
  });
  const loading: Load<ChangesDetail> = { kind: "loading" };
  assert.deepEqual(railView(null, list, loading), { kind: "no-terminal" });
  assert.deepEqual(railView("s1", list, loading), { kind: "not-instance", reason: null });
  assert.deepEqual(railView("plain", list, loading), { kind: "not-instance", reason: "not a git repository" });
  assert.equal(railView("gone", list, loading).kind, "gone");
  assert.equal(railView("busy", list, loading).kind, "unknown");
  assert.equal(railView("m2", list, loading).kind, "loading");
  assert.equal(railView("m2", list, ready(detail())).kind, "detail");
  // 上一个实例的详情还没换掉时不画给新实例。
  assert.equal(railView("m2", list, ready(detail({ address: "other" }))).kind, "loading");
  assert.deepEqual(railView("m2", { kind: "unavailable" }, loading), { kind: "unavailable" });
});

test("railView draws the held detail of the same worktree instead of loading", () => {
  const list = ready<ChangesList>({ worktrees: [summary({ files: 1 }), summary({ address: "busy", state: "budget" })] });
  const held = detail({ address: "other" });
  assert.deepEqual(railView("m2", list, { kind: "loading" }, held), { kind: "detail", detail: held, stale: null });
  // 新实例自己的详情回来了就用它；出错照常报错；数字不可信的实例不借别人的。
  assert.equal((railView("m2", list, ready(detail()), held) as { detail: ChangesDetail }).detail.address, "m2");
  assert.equal(railView("m2", list, { kind: "error", error: new Error("x") }, held).kind, "failed");
  assert.equal(railView("busy", list, { kind: "loading" }, held).kind, "unknown");
});

const diff = (over: Partial<FileDiff> = {}): FileDiff => ({
  path: "a.txt",
  commit: null,
  binary: false,
  unmerged: false,
  too_large: false,
  size: null,
  truncated: false,
  additions: 1,
  deletions: 1,
  hunks: [
    {
      old_start: 1,
      old_lines: 2,
      new_start: 1,
      new_lines: 1,
      section: "fn main",
      rows: [
        { kind: " ", text: "keep", old: 1, new: 1 },
        { kind: "-", text: "old", old: 2, new: null },
        { kind: "\\", text: "No newline at end of file", old: null, new: null },
      ],
    },
  ],
  ...over,
});

test("hunkHeader writes git's range form and omits a count of one", () => {
  assert.equal(hunkHeader({ old_start: 1, old_lines: 2, new_start: 1, new_lines: 1, section: "fn main", rows: [] }), "@@ -1,2 +1 @@ fn main");
  assert.equal(hunkHeader({ old_start: 0, old_lines: 0, new_start: 1, new_lines: 3, section: null, rows: [] }), "@@ -0,0 +1,3 @@");
});

test("diffLines flattens hunks into header and row lines with their kinds", () => {
  const lines = diffLines(diff());
  assert.deepEqual(
    lines.map((line) => (line.type === "hunk" ? `H ${line.text}` : `${line.kind} ${line.sign}|${line.old ?? "-"}|${line.new ?? "-"}`)),
    ["H @@ -1,2 +1 @@ fn main", "ctx  |1|1", "del -|2|-", "meta |-|-"],
  );
});

test("diffNotice prefers binary, then too large, then truncated, then empty", () => {
  assert.equal(diffNotice(diff({ binary: true, truncated: true })), "binary");
  assert.equal(diffNotice(diff({ too_large: true, hunks: [] })), "too_large");
  assert.equal(diffNotice(diff({ truncated: true })), "truncated");
  assert.equal(diffNotice(diff({ hunks: [] })), "empty");
  assert.equal(diffNotice(diff()), null);
});

test("sizeParts and lineCounts", () => {
  assert.deepEqual(sizeParts(512), { value: 512, unit: "B" });
  assert.deepEqual(sizeParts(3 * 1024 * 1024 + 300 * 1024), { value: 3.3, unit: "MiB" });
  assert.equal(lineCounts(file({ binary: true })), null);
  assert.deepEqual(lineCounts(file({ additions: 12, deletions: 3 })), { add: 12, del: 3 });
});

test("big diffs start collapsed, a click or expand-all / collapse-all overrides the default", () => {
  const small = file({ path: "s", additions: 10, deletions: 2 });
  const big = file({ path: "b", additions: 5200, deletions: 0 });
  assert.equal(largeDiff(big), true);
  assert.equal(isExpanded(small, new Map()), true);
  assert.equal(isExpanded(big, new Map()), false);
  assert.equal(isExpanded(big, setAll([small, big], true)), true);
  assert.equal(isExpanded(small, setAll([small, big], false)), false);
  assert.equal(isExpanded(big, new Map([["w:b", true]])), true);
});

test("imageKind knows raster images and svg by extension, case-insensitive", () => {
  assert.equal(imageKind("docs/a.PNG"), "raster");
  assert.equal(imageKind("x.jpeg"), "raster");
  assert.equal(imageKind("x.webp"), "raster");
  assert.equal(imageKind("icons/logo.svg"), "svg");
  assert.equal(imageKind("src/main.rs"), null);
  assert.equal(imageKind("Makefile"), null);
});

test("imageSides shows only the new image for additions, only the old for deletions, both otherwise", () => {
  assert.deepEqual(imageSides(file({ x: "?", y: "?" })), { old: false, new: true });
  assert.deepEqual(imageSides(file({ x: "A", y: ".", staged: true })), { old: false, new: true });
  assert.deepEqual(imageSides(file({ x: ".", y: "D" })), { old: true, new: false });
  assert.deepEqual(imageSides(file({ x: ".", y: "M" })), { old: true, new: true });
  assert.deepEqual(imageSides(file({ x: "R", y: ".", staged: true, orig_path: "a.png" })), { old: true, new: true });
});

test("lineTotals sums the listed files of both groups and sets binaries aside", () => {
  const files = [
    file({ additions: 100, deletions: 30 }),
    file({ staged: true, x: "M", y: ".", additions: 28, deletions: 7 }),
    file({ path: "logo.png", binary: true, additions: null, deletions: null }),
    file({ path: "big.log", y: "?", x: "?", additions: null, deletions: null }),
  ];
  assert.deepEqual(lineTotals(files), { add: 128, del: 37, binary: 1, uncounted: 1 });
  assert.deepEqual(lineTotals([]), { add: 0, del: 0, binary: 0, uncounted: 0 });
});

test("lineTotals takes the commit totals from the backend, not the listed files", () => {
  // 文件表被截到 200 条时，后端的提交合计仍是全部文件的。
  const files = [file({ additions: 5, deletions: 1 }), file({ path: "a.bin", binary: true, additions: null, deletions: null })];
  assert.deepEqual(lineTotals(files, { insertions: 900, deletions: 40 }), { add: 900, del: 40, binary: 1, uncounted: 0 });
});

test("totalsNotes shows a lower bound and a note when the uncommitted list is cut", () => {
  const plain = { add: 10, del: 2, binary: 0, uncounted: 0 };
  assert.deepEqual(totalsNotes(plain, { truncated: false, listed: 3, commit: false }), { lowerBound: false, notes: [] });
  // 只有截断这一条说明时，也要有说明（组件据此画图标）。
  assert.deepEqual(totalsNotes(plain, { truncated: true, listed: 200, commit: false }), {
    lowerBound: true,
    notes: [{ kind: "partial", n: 200 }],
  });
  assert.deepEqual(totalsNotes({ ...plain, binary: 2, uncounted: 1 }, { truncated: true, listed: 200, commit: false }), {
    lowerBound: true,
    notes: [{ kind: "partial", n: 200 }, { kind: "binary", n: 2 }, { kind: "uncounted", n: 1 }],
  });
});

test("totalsNotes keeps commit totals exact and only qualifies the binary count when the list is cut", () => {
  const plain = { add: 900, del: 40, binary: 1, uncounted: 0 };
  assert.deepEqual(totalsNotes(plain, { truncated: false, listed: 5, commit: true }), { lowerBound: false, notes: [{ kind: "binary", n: 1 }] });
  assert.deepEqual(totalsNotes(plain, { truncated: true, listed: 200, commit: true }), {
    lowerBound: false,
    notes: [{ kind: "binary", n: 1 }, { kind: "partial-binary", n: 200 }],
  });
});

test("listedPaths counts a file staged and unstaged once, like the file count beside it", () => {
  assert.equal(listedPaths([file(), file({ staged: true, x: "M", y: "." }), file({ path: "b.txt" })]), 2);
  assert.equal(listedPaths([]), 0);
});
