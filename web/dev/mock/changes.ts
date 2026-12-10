// mock 的 worktree 改动（crew-rs#327，ADR 0011 §3.6 的 JSON 形状，按用户 2026-12-09 的改法：只看本分支自己，
// 不和别的分支比；开发专用，正式构建不带）。
//
// 地址栏 `?mockChanges=1` 打开；不开时 `/api/changes*` 照真 `crew serve` 今天的样子回 404，界面显示「不可用」。
// 对着 `data.ts` 的在岗实例：
// - m2 fe-dev-sidebar：未提交的改动（未暂存、已暂存、同一文件两组都有、重命名、删除、untracked、二进制、
//   超过读取上限、超过显示上限被截断），历史里有它自己的 2 个提交；
// - m3 be-dev-api：没有未提交的改动（干净），历史里有它自己的 3 个提交；
// - m4 fe-dev-old：新仓库还没有第一个提交（`unborn`），2 个 untracked 文件，历史为空；
// - m7 be-dev-new：和 m2 在同一个 worktree（同一份改动与历史），右栏在两者之间切换不重新加载（crew-rs#438）；
// - m6 carol-crew-rs：worktree 已删除（`gone`）；
// - m1 commander：项目自己的检出（`checkout`），干净；
// - m5 t12j 与网页 shell 不在列表里（不是带 worktree 的实例）。
// 每个分支的历史 = 它自己的提交 + 项目的 60 个共同提交（`log?skip=&limit=` 分页）。

import type {
  ChangeCommit,
  ChangeFile,
  ChangesDetail,
  ChangesList,
  ChangesSummary,
  CommitFiles,
  CommitLog,
  DiffHunk,
  DiffRow,
  FileDiff,
  ImageBlob,
} from "../../src/api/types.ts";
import { ICON_AFTER_PNG, ICON_BEFORE_PNG, SCREEN_PNG } from "./images.ts";

/** 新增的 SVG（m3 的第一个提交）：当图片显示，正文另有它的源码 diff。 */
const SVG_FLOW = [
  '<svg xmlns="http://www.w3.org/2000/svg" width="240" height="96" viewBox="0 0 240 96">',
  '  <rect width="240" height="96" fill="#f6f7f9"/>',
  '  <rect x="12" y="30" width="60" height="36" rx="6" fill="#0969da"/>',
  '  <rect x="168" y="30" width="60" height="36" rx="6" fill="#17733a"/>',
  '  <path d="M72 48 H168" stroke="#636c76" stroke-width="3" marker-end="url(#a)"/>',
  '  <defs><marker id="a" viewBox="0 0 10 10" refX="9" refY="5" markerWidth="6" markerHeight="6" orient="auto"><path d="M0 0 L10 5 L0 10 z" fill="#636c76"/></marker></defs>',
  '  <text x="42" y="53" font-size="12" text-anchor="middle" fill="#fff">page</text>',
  '  <text x="198" y="53" font-size="12" text-anchor="middle" fill="#fff">serve</text>',
  "</svg>",
].join("\n");

export const CHANGES_ON = new URLSearchParams(globalThis.location?.search ?? "").get("mockChanges") === "1";

const ROOT = "/home/dev/crew-rs";
const now = Date.now();
const ago = (minutes: number) => new Date(now - minutes * 60_000).toISOString();
const sha = (seed: string) => {
  let h = 0x811c9dc5;
  let out = "";
  for (let round = 0; out.length < 40; round += 1) {
    for (const ch of `${seed}:${round}`) h = Math.imul(h ^ ch.charCodeAt(0), 0x01000193) >>> 0;
    out += h.toString(16).padStart(8, "0");
  }
  return out.slice(0, 40);
};

function file(path: string, x: string, y: string, staged: boolean, additions: number | null, deletions: number | null, extra: Partial<ChangeFile> = {}): ChangeFile {
  return { path, orig_path: null, x, y, staged, additions, deletions, binary: false, ...extra };
}

function commit(seed: string, subject: string, minutes: number, author: string, files: number, insertions: number, deletions: number, parents: string[] = []): ChangeCommit {
  const full = sha(seed);
  return { sha: full, parents, short: full.slice(0, 7), subject, author_name: author, author_time: ago(minutes), files, insertions, deletions };
}

// ---- 未提交的改动 ----

const M2_FILES: ChangeFile[] = [
  file("web/src/shell/Instances.tsx", "M", "M", false, 18, 4),
  file("web/src/app.css", ".", "M", false, 9, 1),
  file("web/src/shell/oldBadge.ts", ".", "D", false, 0, 23),
  file("web/src/shell/rail.test.ts", "?", "?", false, 24, 0),
  file("docs/screens/rail-dark.png", "?", "?", false, null, null, { binary: true }),
  file("web/dev/mock/fixtures/replay.log", ".", "M", false, 5200, 0),
  file("tmp/trace.json", "?", "?", false, null, null),
  file("desktop/icons/icon-64.png", ".", "M", false, null, null, { binary: true }),
  file("web/src/shell/sideWidth.ts", "R", ".", true, 12, 3, { orig_path: "web/src/shell/asideWidth.ts" }),
  file("web/src/shell/Instances.tsx", "M", "M", true, 3, 1),
  file("web/src/shell/rail.ts", "A", ".", true, 18, 0),
];

const M4_FILES: ChangeFile[] = [file("README.md", "?", "?", false, 12, 0), file("src/main.rs", "?", "?", false, 3, 0)];

// ---- 历史 ----

const SUBJECTS = [
  "fix(web): reserve the sidebar scrollbar gutter so rows don't shift",
  "feat: ask staff to write doing in the task's language",
  "feat(web): hc install dialog UI with mock installer",
  "fix(serve): keep the stdio channel open across restarts",
  "docs: PLAN §4.26 keyboard table for split panes",
  "refactor(memory): move similarity scoring into memory::similar",
  "test(cli): cover crew brief --json for remote terminals",
  "feat(desktop): remember the run location per window",
  "fix(term): WebGL atlas resend after merge",
  "chore: bump pnpm to 10.24",
];
const AUTHORS = ["fe-dev", "be-dev", "commander", "qa"];

/**
 * 项目的共同历史（40 个主线提交 M0…M39，M0 最新）里合进来 4 条分支，给侧栏的提交图一段带分叉与合并的历史：
 * F1（2 个提交，从 M6 分出、在 M2 合并）、F2（1 个，M13 → M10）、F4（1 个，M22 → M15）与 F3（2 个，M21 → M18）
 * 在时间上重叠，那一段要 3 条泳道。顺序照 `git log` 默认（子提交一定在父提交前面，分支提交按时间插在主线之间）。
 */
const MERGES: Record<string, string> = { M2: "F1a", M10: "F2a", M15: "F4a", M18: "F3a" };
const SIDE: Record<string, { parent: string; subject: string }> = {
  F1a: { parent: "F1b", subject: "feat(web): keyboard focus moves into the rail" },
  F1b: { parent: "M6", subject: "feat(web): rail toggle button in the top bar" },
  F2a: { parent: "M13", subject: "fix(hc): retry attach when the socket is busy" },
  F4a: { parent: "M22", subject: "docs(i18n): glossary entries for worktree terms" },
  F3a: { parent: "F3b", subject: "test(memory): similar entries across scopes" },
  F3b: { parent: "M21", subject: "feat(memory): crew_mem_update keeps the title" },
};
const ORDER = [
  "M0", "M1", "M2", "M3", "F1a", "M4", "F1b", "M5", "M6", "M7", "M8", "M9", "M10", "F2a", "M11", "M12", "M13", "M14",
  "M15", "M16", "F4a", "M17", "M18", "M19", "F3a", "M20", "F3b",
  ...Array.from({ length: 19 }, (_, i) => `M${21 + i}`),
];
const id = (name: string) => sha(`main-${name}`);
const PROJECT_LOG: ChangeCommit[] = ORDER.map((name, i) => {
  const side = SIDE[name];
  if (side !== undefined) return commit(`main-${name}`, side.subject, 300 + i * 190, AUTHORS[(i + 1) % AUTHORS.length] ?? "dev", 2, 40, 6, [id(side.parent)]);
  const n = Number(name.slice(1));
  const next = n < 39 ? [id(`M${n + 1}`)] : [];
  const merged = MERGES[name];
  const subject = merged !== undefined ? `Merge branch '${SIDE[merged]?.subject.split(":")[0] ?? "feature"}'` : `${SUBJECTS[n % SUBJECTS.length]}${n >= SUBJECTS.length ? ` (#${400 - n})` : ""}`;
  return commit(`main-${name}`, subject, 300 + i * 190, AUTHORS[n % AUTHORS.length] ?? "dev", 1 + (n % 4), 5 + ((n * 37) % 120), (n * 13) % 40, merged === undefined ? next : [...next, id(merged)]);
});

const M2_OWN: ChangeCommit[] = [
  commit("m2-c2", "test(web): cover the rail width and its open state", 38, "fe-dev", 1, 36, 0, [sha("m2-c1")]),
  commit("m2-c1", "feat(web): add a right rail for worktree changes", 135, "fe-dev", 3, 212, 14, [id("M0")]),
];
const M3_OWN: ChangeCommit[] = [
  commit("m3-c3", "test(changes): fixtures for renames and untracked directories", 190, "be-dev", 3, 52, 4, [sha("m3-c2")]),
  commit("m3-c2", "feat(changes): parse git status --porcelain=v2", 250, "be-dev", 2, 194, 1, [sha("m3-c1")]),
  commit("m3-c1", "feat(serve): add GET /api/changes", 280, "be-dev", 4, 167, 3, [id("M1")]),
];

/** 特意写出来的提交改了哪些文件；其余提交按 sha 造 1–4 个。 */
const COMMIT_FILES: Record<string, ChangeFile[]> = {
  [sha("m2-c2")]: [file("web/src/shell/rail.test.ts", "A", ".", false, 36, 0)],
  [sha("m2-c1")]: [
    file("web/src/shell/RightRail.tsx", "A", ".", false, 150, 0),
    file("web/src/App.tsx", "M", ".", false, 54, 12),
    file("web/src/app.css", "M", ".", false, 8, 2),
  ],
  [sha("m3-c3")]: [
    file("tests/fixtures/changes/rename.txt", "A", ".", false, 12, 0),
    file("tests/fixtures/changes/untracked-dir.txt", "A", ".", false, 9, 0),
    file("src/changes/parse.rs", "M", ".", false, 31, 4),
  ],
  [sha("m3-c2")]: [file("src/changes/parse.rs", "A", ".", false, 188, 0), file("src/changes/mod.rs", "M", ".", false, 6, 1)],
  [sha("m3-c1")]: [
    file("src/serve/changes_api.rs", "A", ".", false, 142, 0),
    file("src/serve/mod.rs", "M", ".", false, 4, 0),
    file("docs/PLAN.md", "M", ".", false, 21, 3),
    file("assets/api-flow.svg", "A", ".", false, SVG_FLOW.split("\n").length, 0),
  ],
};

const POOL = ["src/serve/mod.rs", "web/src/App.tsx", "docs/PLAN.md", "src/memory/similar.rs", "web/src/app.css", "desktop/src/launch.rs", "src/cli/brief.rs"];

function filesOf(c: ChangeCommit): ChangeFile[] {
  const known = COMMIT_FILES[c.sha];
  if (known !== undefined) return known;
  const start = parseInt(c.sha.slice(0, 4), 16) % POOL.length;
  return Array.from({ length: c.files }, (_, i) =>
    file(POOL[(start + i) % POOL.length] ?? "README.md", "M", ".", false, Math.max(1, Math.round(c.insertions / c.files)), Math.round(c.deletions / c.files)),
  );
}

interface Entry {
  summary: ChangesSummary;
  files: ChangeFile[];
  log: ChangeCommit[] | null;
}

function entry(summary: Omit<ChangesSummary, "files">, files: ChangeFile[], log: ChangeCommit[] | null): Entry {
  // 文件数按路径去重：同一文件两组都有（`MM`）只算一个。
  const counted = summary.state === "ok" || summary.state === "unborn";
  return { summary: { ...summary, files: counted ? new Set(files.map((f) => f.path)).size : null }, files, log };
}

const ENTRIES: Entry[] = [
  entry({ address: "m1", name: "commander", branch: "main", cwd: ROOT, kind: "checkout", state: "ok", reason: null }, [], PROJECT_LOG),
  entry(
    { address: "m2", name: "fe-dev-sidebar", branch: "feat/changes-rail", cwd: `${ROOT}/.crew/worktrees/sidebar`, kind: "worktree", state: "ok", reason: null },
    M2_FILES,
    [...M2_OWN, ...PROJECT_LOG],
  ),
  // 和 m2 同一个 worktree 的另一个实例（crew-rs#438）：右栏在两者之间切换时不重新加载。
  entry(
    { address: "m7", name: "be-dev-new", branch: "feat/changes-rail", cwd: `${ROOT}/.crew/worktrees/sidebar`, kind: "worktree", state: "ok", reason: null },
    M2_FILES,
    [...M2_OWN, ...PROJECT_LOG],
  ),
  entry(
    { address: "m3", name: "be-dev-api", branch: "feat/changes-api", cwd: `${ROOT}/.crew/worktrees/changes-api`, kind: "worktree", state: "ok", reason: null },
    [],
    [...M3_OWN, ...PROJECT_LOG.slice(1)],
  ),
  entry({ address: "m4", name: "fe-dev-old", branch: "main", cwd: "/home/dev/scratch/new-tool", kind: "worktree", state: "unborn", reason: null }, M4_FILES, []),
  entry(
    {
      address: "m6",
      name: "carol-crew-rs",
      branch: "feat/carol-notes",
      cwd: `${ROOT}/.crew/worktrees/carol-notes`,
      kind: "worktree",
      state: "gone",
      reason: "worktree removed, branch feat/carol-notes still exists",
    },
    [],
    null,
  ),
];

const find = (address: string) => ENTRIES.find((e) => e.summary.address === address);

export function changesList(): ChangesList {
  return { worktrees: ENTRIES.map((e) => e.summary) };
}

export function changesDetail(address: string): ChangesDetail | null {
  const found = find(address);
  if (found === undefined) return null;
  return {
    ...found.summary,
    project: ROOT,
    worktree: found.summary.cwd,
    detached: false,
    head: found.log?.[0]?.sha ?? null,
    file_list: found.files,
    files_truncated: false,
  };
}

/** 历史分页；worktree 没了（`gone`）回 `null`（404）。 */
export function commitLog(address: string, skip: number, limit: number): CommitLog | null {
  const log = find(address)?.log;
  if (log === null || log === undefined) return null;
  return { commits: log.slice(skip, skip + limit), has_more: skip + limit < log.length };
}

export function commitFiles(address: string, commitSha: string): CommitFiles | null {
  const c = find(address)?.log?.find((entry) => entry.sha === commitSha);
  if (c === undefined) return null;
  return { sha: commitSha, commit: c, files: filesOf(c), files_truncated: false };
}

// ---- diff ----

/** 写成 unified diff 的样子（` ` / `+` / `-` 开头），行号按 hunk 起点自己数。 */
function hunk(oldStart: number, newStart: number, section: string | null, lines: string[]): DiffHunk {
  let o = oldStart;
  let n = newStart;
  const rows: DiffRow[] = lines.map((line) => {
    const kind = line[0] as DiffRow["kind"];
    const text = line.slice(1);
    if (kind === "+") return { kind, text, old: null, new: n++ };
    if (kind === "-") return { kind, text, old: o++, new: null };
    if (kind === "\\") return { kind, text, old: null, new: null };
    return { kind: " ", text, old: o++, new: n++ };
  });
  return { old_start: oldStart, old_lines: o - oldStart, new_start: newStart, new_lines: n - newStart, section, rows };
}

function counted(path: string, commitSha: string | null, hunks: DiffHunk[], extra: Partial<FileDiff> = {}): FileDiff {
  const rows = hunks.flatMap((h) => h.rows);
  return {
    path,
    commit: commitSha,
    binary: false,
    unmerged: false,
    too_large: false,
    size: null,
    truncated: false,
    additions: rows.filter((r) => r.kind === "+").length,
    deletions: rows.filter((r) => r.kind === "-").length,
    hunks,
    ...extra,
  };
}

/** 新文件：全是 `+`。 */
function added(path: string, commitSha: string | null, lines: number, sample: (i: number) => string): FileDiff {
  return counted(path, commitSha, [hunk(0, 1, null, Array.from({ length: lines }, (_, i) => `+${sample(i)}`))]);
}

const INSTANCES_UNSTAGED = [
  hunk(440, 440, "export function InstancesPane({", [
    "   // 照旧是名字 + 实例后缀一行，整行（主名 + faint 说明）也由同一个 `FadeLine` 淡出。",
    "   // doing 仍然代替实例后缀（见 `instanceNote`），全文也留在行的 `title` 里。",
    "-  const nameCell = (terminal: HcTerminal) => {",
    "+  const nameCell = (terminal: HcTerminal, badge: ReactNode = null) => {",
    "     // 员工名要按实例名补出来：派出去的实例有终端名、不带 `crew.staff`，显示名右边仍要认得出是谁；",
    "     const names = { instance: terminal.name, staff: staffOfInstance(terminal, staffNames), alias: terminal.alias };",
    "     const shown = shownOf(terminal);",
  ]),
  hunk(591, 591, "const instanceRow = (", [
    "         {options.extra}",
    "         {agentIcon(terminal.agent)}",
    "         {nameCell(terminal)}",
    "+        {/* 改动徽标（ADR 0011 §3.1）：在名字与状态图标之间、不参与名字的淡出；没有改动时不占位。 */}",
    "+        {terminal.address ? (",
    "+          <ChangesBadge",
    "+            summary={changes.byAddress.get(terminal.address)}",
    "+            base={changes.base}",
    "+            name={spoken}",
    "+            onOpen={() => changes.open(terminal.address ?? \"\")}",
    "+          />",
    "+        ) : null}",
    "         {statusIcon(iconWithReports(terminal.status ?? terminal.state, options.children))}",
    "       </div>",
    "     );",
    "-  };",
    "+  };",
    "+",
    "+  /** 徽标的数字只在 `changes/model.ts` 里算一次（侧栏、整页共用）。 */",
    "+  const badgeOf = (address: string) => summaryBadge(changes.byAddress.get(address));",
    "+",
    "+  const hasBadge = (address: string | undefined) => address !== undefined && badgeOf(address) !== null;",
  ]),
];

const DIFFS: Record<string, (staged: boolean) => FileDiff> = {
  "web/src/shell/Instances.tsx": (staged) =>
    staged
      ? counted("web/src/shell/Instances.tsx", null, [
          hunk(15, 15, null, [
            ' import { type CSSProperties, type KeyboardEvent, type ReactNode, useEffect, useLayoutEffect, useRef, useState } from "react";',
            ' import { type Deferred } from "../api/client";',
            '-import type { HcTerminal, InstanceGroup, InstanceNode, Instances } from "../api/types";',
            '+import type { ChangesSummary, HcTerminal, InstanceGroup, InstanceNode, Instances } from "../api/types";',
            '+import { ChangesBadge } from "../changes/ChangesBadge";',
            '+import { summaryBadge } from "../changes/model";',
            ' import { ChevronDown, ChevronRight, TriangleExclamationPoint } from "lucide-react";',
          ]),
        ])
      : counted("web/src/shell/Instances.tsx", null, INSTANCES_UNSTAGED),
  "web/src/app.css": () =>
    counted("web/src/app.css", null, [
      hunk(522, 522, ".row.inst .name, .row.grp .name { flex: 1 1 auto; min-width: 0; text-overflow: clip; }", [
        " .inst-st { flex: none; width: 12px; justify-content: center; position: relative; }",
        "-.inst-st::after { content: \"\"; position: absolute; right: 0; top: calc(100% + 6px); }",
        "+/* 改动徽标：名字淡出到它左边为止，它自己不缩、不折行。 */",
        "+.chg-badge { flex: none; display: inline-flex; align-items: center; gap: 6px; height: 18px; padding: 0 5px; }",
        "+.chg-badge:hover { border-color: var(--line2); background: var(--panel2); }",
        "+.chg-b-files { color: var(--w); }",
        "+.chg-b-ahead { color: var(--d); }",
        "+.chg-b-behind { color: var(--b); }",
        "+.inst-st::after { content: \"\"; position: absolute; right: 0; top: calc(100% + 6px); z-index: 4; }",
        "+.rail-handle { position: absolute; top: 0; bottom: 0; left: calc(var(--sash-hit) / -2); }",
        "+#rail { position: relative; flex: none; width: var(--rail-w, 360px); }",
        " .inst-st:hover::after { content: attr(data-status); opacity: 1; }",
        "\\No newline at end of file",
      ]),
    ]),
  "web/src/shell/oldBadge.ts": () =>
    counted("web/src/shell/oldBadge.ts", null, [
      hunk(1, 0, null, [
        "-// 旧的计数徽标：只数文件，不看 commit（被 changes/ChangesBadge.tsx 取代）。",
        "-",
        '-import type { HcTerminal } from "../api/types";',
        "-",
        "-export function oldBadge(terminal: HcTerminal): string | null {",
        "-  const n = (terminal as { dirty?: number }).dirty ?? 0;",
        "-  return n > 0 ? String(n) : null;",
        "-}",
        ...Array.from({ length: 15 }, (_, i) => `-// legacy line ${i + 1}`),
      ]),
    ]),
  "web/src/shell/rail.test.ts": () =>
    added("web/src/shell/rail.test.ts", null, 24, (i) =>
      [
        "// 右侧侧栏的宽度与开合。",
        "",
        'import assert from "node:assert/strict";',
        'import { test } from "node:test";',
        "",
        'import { clampRail, RAIL_MIN, railMax } from "./rail.ts";',
        "",
        'test("rail width is clamped", () => {',
        "  assert.equal(railMax(1920), 720);",
        "  assert.equal(clampRail(100, 1920), RAIL_MIN);",
        "});",
      ][i] ?? `// case ${i}`,
    ),
  "web/dev/mock/fixtures/replay.log": () => ({
    ...added("web/dev/mock/fixtures/replay.log", null, 5000, (i) =>
      i === 7
        ? `[replay] ${"x".repeat(2000)}`
        : `[${String(i).padStart(5, "0")}] attach t2df: wrote ${((i * 7919) % 16384) + 1} bytes, frame ${i % 60}, chunk ${(i * 31) % 97}`,
    ),
    additions: 5200,
    truncated: true,
  }),
  "web/src/shell/sideWidth.ts": () =>
    counted("web/src/shell/sideWidth.ts", null, [
      hunk(1, 1, null, [
        "-// 左栏宽度（PLAN §4.14）：拖动条、方向键改宽度，存下来（`i18n/prefs.ts`）。",
        "+// 侧栏宽度（左栏与右侧侧栏共用）：拖动条、方向键改宽度，存下来（`i18n/prefs.ts`）。",
        " //",
        " // 纯逻辑，`web-test` 直接测。",
      ]),
      hunk(20, 20, "export function maxWidth(viewport: number): number {", [
        "-export function clampWidth(width: number, viewport: number): number {",
        "-  if (!Number.isFinite(width)) return ASIDE_DEFAULT;",
        "-  return Math.min(Math.max(Math.round(width), ASIDE_MIN), maxWidth(viewport));",
        "+export interface SideLimits {",
        "+  default: number;",
        "+  min: number;",
        "+  max: number;",
        "+  maxRatio: number;",
        "+}",
        "+",
        "+export function clampSide(limits: SideLimits, width: number, viewport: number): number {",
        "+  if (!Number.isFinite(width)) return limits.default;",
        "+  const max = Math.max(limits.min, Math.min(limits.max, Math.floor(viewport * limits.maxRatio)));",
        "+  return Math.min(Math.max(Math.round(width), limits.min), max);",
        " }",
      ]),
    ]),
  "web/src/shell/rail.ts": () =>
    added("web/src/shell/rail.ts", null, 18, (i) =>
      [
        "// 右侧侧栏的宽度与开合（crew-rs#327）。",
        "",
        "export const RAIL_DEFAULT = 360;",
        "export const RAIL_MIN = 260;",
        "export const RAIL_MAX = 720;",
      ][i] ?? `export const RAIL_${i} = ${i * 16};`,
    ),
};

export function fileDiff(address: string, path: string, commitSha: string | null, staged: boolean): FileDiff | null {
  const found = find(address);
  if (found === undefined) return null;
  if (commitSha !== null) {
    const c = found.log?.find((entry) => entry.sha === commitSha);
    const entryFile = c === undefined ? undefined : filesOf(c).find((f) => f.path === path);
    if (entryFile === undefined) return null;
    if (entryFile.binary) return counted(path, commitSha, [], { binary: true, size: 48_213, additions: 0, deletions: 0 });
    if (path === "assets/api-flow.svg") return added(path, commitSha, SVG_FLOW.split("\n").length, (i) => SVG_FLOW.split("\n")[i] ?? "");
    const lines = entryFile.additions ?? 0;
    const removed = entryFile.deletions ?? 0;
    if (entryFile.x === "A") return added(path, commitSha, lines, (i) => (path.endsWith(".rs") ? `    // ${path} line ${i + 1}` : `line ${i + 1} of ${path}`));
    return counted(path, commitSha, [
      hunk(10, 10, "fn handle(request: &Request) -> Response {", [
        "     let address = split_address(request.path());",
        ...Array.from({ length: removed }, (_, i) => `-    let old_${i} = legacy_${i}(address);`),
        ...Array.from({ length: lines }, (_, i) => `+    let next_${i} = changes::read_${i}(address)?;`),
        "     Ok(json(200, &body))",
      ]),
    ]);
  }
  const entryFile = found.files.find((f) => f.path === path && f.staged === staged);
  if (entryFile === undefined) return null;
  if (entryFile.binary) return counted(path, null, [], { binary: true, size: 183_421, additions: 0, deletions: 0 });
  if (address === "m4") return added(path, null, entryFile.additions ?? 1, (i) => (path.endsWith(".rs") ? ["fn main() {", '    println!("hello");', "}"][i] ?? "" : `line ${i + 1} of the new README`));
  if (path === "tmp/trace.json") return counted(path, null, [], { too_large: true, size: 3 * 1024 * 1024 + 314_572, additions: 0, deletions: 0 });
  return DIFFS[path]?.(staged) ?? null;
}

const b64 = (text: string) => btoa(text);
const bytes = (base64: string) => atob(base64).length;

/** 图片某一侧的字节（`/image?side=old|new`）。 */
export function imageSide(address: string, path: string, side: "old" | "new", commitSha: string | null, staged: boolean): ImageBlob | null {
  const found = find(address);
  if (found === undefined) return null;
  const blob = (mime: string, data: string): ImageBlob => ({ path, side, mime, size: bytes(data), too_large: false, data });
  if (commitSha === null) {
    const entryFile = found.files.find((f) => f.path === path && f.staged === staged);
    if (entryFile === undefined) return null;
    if (path === "docs/screens/rail-dark.png" && side === "new") return blob("image/png", SCREEN_PNG);
    if (path === "desktop/icons/icon-64.png") return blob("image/png", side === "old" ? ICON_BEFORE_PNG : ICON_AFTER_PNG);
    return null;
  }
  if (path === "assets/api-flow.svg" && side === "new" && found.log?.some((c) => c.sha === commitSha)) return blob("image/svg+xml", b64(SVG_FLOW));
  return null;
}
