// worktree 改动（crew-rs#327，ADR 0011）：状态 → 显示的纯函数。左栏徽标、右侧侧栏、整页改动页共用这一份，
// 同一个数字只在这里算一次。不碰 DOM、不发请求，`make web-test` 直接测（`model.test.ts`）。

import type { ChangeCommit, ChangeFile, ChangesDetail, ChangesList, ChangesSummary, DiffHunk, FileDiff } from "../api/types";
import type { Msg, Params } from "../i18n/core";

export type Translate = (msg: Msg, params?: Params) => string;

/** 一次读取的结果。轮询失败时保留上一次的数据（`stale`），界面照旧画、另给一行错误。 */
export type Load<T> =
  | { kind: "loading" }
  | { kind: "ready"; data: T; stale: unknown }
  /** 服务端没有这组接口（404）：老版本 `crew serve`，或 mock 没开 `mockChanges`。 */
  | { kind: "unavailable" }
  | { kind: "error"; error: unknown };

export function dataOf<T>(load: Load<T>): T | null {
  return load.kind === "ready" ? load.data : null;
}

/**
 * 实例行上的徽标（ADR 0011 §3.1；用户 2026-12-09：只看本分支自己，不和别的分支比）：未提交的改动文件数。0 不显示；
 * 状态不明（`gone`、`error`、`budget` 一类）也不显示——数字不可信时宁可不画，不画成「干净」。
 */
export function summaryBadge(summary: ChangesSummary | null | undefined): number | null {
  if (summary === null || summary === undefined || !summaryBadgeable(summary)) return null;
  const files = Math.max(0, summary.files ?? 0);
  return files === 0 ? null : files;
}

/** 徽标的完整句子（`title` / `aria-label`）：「4 changed files」。 */
export function badgeSentence(files: number, t: Translate): string {
  return t(["{n} uncommitted changed file", "{n} uncommitted changed files"], { n: files });
}

/** 这个状态下的数字可信（有文件表可看）：`ok`，或还没有第一个提交。 */
export function summaryBadgeable(summary: Pick<ChangesSummary, "state">): boolean {
  return summary.state === "ok" || summary.state === "unborn";
}

/** 地址 → Summary。远端地址、没有 `crew.project` 标签的终端不在表里（ADR 0011 §3.10）。 */
export function summaryMap(list: ChangesList | null): ReadonlyMap<string, ChangesSummary> {
  return new Map((list?.worktrees ?? []).map((entry) => [entry.address, entry]));
}

/** 项目汇总（侧栏没有对应实例时）：有未提交改动的实例，按文件数从多到少。 */
export function changedInstances(list: ChangesList | null): ChangesSummary[] {
  const rows = (list?.worktrees ?? []).flatMap((entry) => {
    const files = summaryBadge(entry);
    return files === null ? [] : [{ entry, files }];
  });
  rows.sort((a, b) => b.files - a.files || a.entry.address.localeCompare(b.entry.address));
  return rows.map((row) => row.entry);
}

/** 文件状态（显示成一两个字母，同 `git status --short`）。 */
export type FileStatus = "M" | "A" | "D" | "R" | "C" | "T" | "U" | "??";

const LETTERS: ReadonlySet<string> = new Set(["M", "A", "D", "R", "C", "T", "U"]);

/**
 * 已暂存组看索引列 `x`，未暂存组看工作区列 `y`；commit 里的文件只有 `x`（`y` 是 `.`）。untracked 是 `??`。
 * 认不出的字母按 `M` 显示，不丢行。
 */
export function fileStatus(file: ChangeFile): FileStatus {
  if (file.x === "?" || file.y === "?") return "??";
  const letter = file.staged ? file.x : file.y !== "." ? file.y : file.x;
  return LETTERS.has(letter) ? (letter as FileStatus) : "M";
}

/** 状态的读法（`aria-label` / `title`）。 */
export function statusName(status: FileStatus): Msg {
  switch (status) {
    case "M":
      return "Modified";
    case "A":
      return "Added";
    case "D":
      return "Deleted";
    case "R":
      return "Renamed";
    case "C":
      return "Copied from another file";
    case "T":
      return "Type changed";
    case "U":
      return "Conflicted";
    case "??":
      return "Untracked";
  }
}

/** 列表里的一行要用的唯一键：同一路径可以同时在两组里（`MM`）。 */
export function fileKey(file: Pick<ChangeFile, "path" | "staged">): string {
  return `${file.staged ? "s" : "w"}:${file.path}`;
}

export interface FileGroups {
  /** 未暂存（含 untracked）。先列它：员工多半没有 `git add`（ADR 0011 §3.11 的顺序）。 */
  unstaged: ChangeFile[];
  staged: ChangeFile[];
}

export function fileGroups(files: readonly ChangeFile[]): FileGroups {
  return {
    unstaged: files.filter((file) => !file.staged),
    staged: files.filter((file) => file.staged),
  };
}

/** 路径拆成目录与文件名：列表里目录淡显、文件名正常色，长路径从目录那段开始让位。 */
export function splitPath(path: string): { dir: string; base: string } {
  const at = path.lastIndexOf("/", path.endsWith("/") ? path.length - 2 : path.length);
  return at < 0 ? { dir: "", base: path } : { dir: path.slice(0, at + 1), base: path.slice(at + 1) };
}

/**
 * 整页多文件 diff 里一个文件默认收起的门槛（增删行数之和）：再大的照样能展开，只是不在打开页面时一次画出来
 * （同 GitHub「Large diffs are not rendered by default」）。
 */
export const LARGE_DIFF_LINES = 1000;

export function largeDiff(file: Pick<ChangeFile, "additions" | "deletions">): boolean {
  return (file.additions ?? 0) + (file.deletions ?? 0) > LARGE_DIFF_LINES;
}

/**
 * 每个文件区块展开没有：用户点过的（`overrides`）为准，没点过的看默认（大 diff 收起，其余展开）。
 * 「全部展开 / 全部收起」就是把每个键都写进 `overrides`。
 */
export function isExpanded(file: Pick<ChangeFile, "path" | "staged" | "additions" | "deletions">, overrides: ReadonlyMap<string, boolean>): boolean {
  return overrides.get(fileKey(file)) ?? !largeDiff(file);
}

export function setAll(files: readonly Pick<ChangeFile, "path" | "staged">[], expanded: boolean): Map<string, boolean> {
  return new Map(files.map((file) => [fileKey(file), expanded]));
}

/** 整页 / 侧栏的打开定位：工作区内容里带着它，类型以工作区模型为准。 */
export type { ChangesPick } from "../workspace/model/sheets";

/** 侧栏 / 整页里 commit 那一行要显示的东西。`ago` 由组件按界面语言格式化。 */
export interface CommitRow {
  sha: string;
  short: string;
  subject: string;
  author: string;
  ago: Ago;
}

export interface Ago {
  value: number;
  unit: "second" | "minute" | "hour" | "day" | "week" | "month" | "year";
}

/** 距今多久（给 `Intl.RelativeTimeFormat`）：负数 = 过去。时间读不出按「刚刚」。 */
export function agoOf(iso: string, now: number): Ago {
  const at = Date.parse(iso);
  if (!Number.isFinite(at)) return { value: 0, unit: "second" };
  const seconds = Math.round((at - now) / 1000);
  const abs = Math.abs(seconds);
  if (abs < 60) return { value: seconds, unit: "second" };
  if (abs < 3600) return { value: Math.round(seconds / 60), unit: "minute" };
  if (abs < 86_400) return { value: Math.round(seconds / 3600), unit: "hour" };
  if (abs < 7 * 86_400) return { value: Math.round(seconds / 86_400), unit: "day" };
  if (abs < 30 * 86_400) return { value: Math.round(seconds / (7 * 86_400)), unit: "week" };
  if (abs < 365 * 86_400) return { value: Math.round(seconds / (30 * 86_400)), unit: "month" };
  return { value: Math.round(seconds / (365 * 86_400)), unit: "year" };
}

export function commitRows(commits: readonly ChangeCommit[], now: number): CommitRow[] {
  return commits.map((commit) => ({
    sha: commit.sha,
    short: commit.short,
    subject: commit.subject,
    author: commit.author_name,
    ago: agoOf(commit.author_time, now),
  }));
}

/**
 * 侧栏显示哪一种内容（ADR 0011 §3.11 的空态）：
 * - `no-terminal`：聚焦的不是终端（员工页、设置、协作图、空工作区）→ 项目汇总；
 * - `unavailable`：服务端没有这组接口；
 * - `not-instance`：聚焦的终端不在改动列表里（网页 shell、远端终端、不是 git 目录、别的项目）；
 * - `gone`：worktree 目录没了（§3.10 第一行），`reason` 是服务端那一行英文；
 * - `unknown`：数字不可信（`budget` / `overflow` / `error` / `no_git`），不显示成「干净」；
 * - `loading` / `detail`；新实例的详情还在路上时，`held`（`loadState.ts::heldDetail` 选出的上一份）照样画成 `detail`，
 *   不闪「载入中」（crew-rs#438）。
 */
export type RailView =
  | { kind: "no-terminal" }
  | { kind: "unavailable" }
  | { kind: "loading" }
  | { kind: "not-instance"; reason: string | null }
  | { kind: "gone"; summary: ChangesSummary }
  | { kind: "unknown"; summary: ChangesSummary }
  | { kind: "failed"; error: unknown }
  | { kind: "detail"; detail: ChangesDetail; stale: unknown };

export function railView(
  address: string | null,
  list: Load<ChangesList>,
  detail: Load<ChangesDetail>,
  held: ChangesDetail | null = null,
): RailView {
  if (address === null) return { kind: "no-terminal" };
  if (list.kind === "unavailable") return { kind: "unavailable" };
  if (list.kind === "loading") return { kind: "loading" };
  if (list.kind === "error") return { kind: "failed", error: list.error };
  const summary = list.data.worktrees.find((entry) => entry.address === address);
  if (summary === undefined) return { kind: "not-instance", reason: null };
  if (summary.state === "gone") return { kind: "gone", summary };
  if (summary.state === "not_git" || summary.state === "other_project") return { kind: "not-instance", reason: summary.reason };
  if (!summaryBadgeable(summary)) return { kind: "unknown", summary };
  if (detail.kind === "ready" && detail.data.address === address) return { kind: "detail", detail: detail.data, stale: detail.stale };
  if (detail.kind === "error") return { kind: "failed", error: detail.error };
  if (detail.kind === "unavailable") return { kind: "unavailable" };
  if (held !== null) return { kind: "detail", detail: held, stale: null };
  return { kind: "loading" };
}

/** diff 区要画的一行：hunk 头，或一行内容。 */
export type DiffLine =
  | { type: "hunk"; key: string; text: string }
  | { type: "row"; key: string; kind: "ctx" | "add" | "del" | "meta"; sign: string; old: number | null; new: number | null; text: string };

/** `@@ -1,3 +1,4 @@ section`（同 git 的写法；行数为 1 时 git 省略 `,1`，这里照抄）。 */
export function hunkHeader(hunk: DiffHunk): string {
  const range = (start: number, lines: number) => (lines === 1 ? `${start}` : `${start},${lines}`);
  const head = `@@ -${range(hunk.old_start, hunk.old_lines)} +${range(hunk.new_start, hunk.new_lines)} @@`;
  return hunk.section === null || hunk.section === "" ? head : `${head} ${hunk.section}`;
}

export function diffLines(diff: FileDiff): DiffLine[] {
  const out: DiffLine[] = [];
  diff.hunks.forEach((hunk, h) => {
    out.push({ type: "hunk", key: `h${h}`, text: hunkHeader(hunk) });
    hunk.rows.forEach((row, r) => {
      const kind = row.kind === "+" ? "add" : row.kind === "-" ? "del" : row.kind === "\\" ? "meta" : "ctx";
      out.push({ type: "row", key: `h${h}r${r}`, kind, sign: row.kind === "\\" ? "" : row.kind, old: row.old, new: row.new, text: row.text });
    });
  });
  return out;
}

/**
 * diff 区的提示（优先级从高到低）：二进制、太大没读、截断（照样画已有的行，末尾补一句）、没有内容（只改了权限 /
 * 空文件）。都没有是 `null`。
 */
export type DiffNotice = "binary" | "too_large" | "truncated" | "empty" | null;

export function diffNotice(diff: FileDiff): DiffNotice {
  if (diff.binary) return "binary";
  if (diff.too_large) return "too_large";
  if (diff.truncated) return "truncated";
  if (diff.hunks.length === 0) return "empty";
  return null;
}

/** 大小 → 数值 + 单位（KiB / MiB，同 ADR 里写的上限单位）。数值由组件按界面语言格式化。 */
export function sizeParts(bytes: number): { value: number; unit: "B" | "KiB" | "MiB" | "GiB" } {
  if (bytes < 1024) return { value: bytes, unit: "B" };
  if (bytes < 1024 ** 2) return { value: Math.round((bytes / 1024) * 10) / 10, unit: "KiB" };
  if (bytes < 1024 ** 3) return { value: Math.round((bytes / 1024 ** 2) * 10) / 10, unit: "MiB" };
  return { value: Math.round((bytes / 1024 ** 3) * 10) / 10, unit: "GiB" };
}

/** 按扩展名认图片（大小写不敏感）；不是图片时 `null`。`svg` 单独标出：它要走 `<img>`（见 `ImageDiff.tsx`）。 */
export function imageKind(path: string): "raster" | "svg" | null {
  const ext = /\.([A-Za-z0-9]+)$/u.exec(path)?.[1]?.toLowerCase();
  if (ext === undefined) return null;
  if (ext === "svg") return "svg";
  return ["png", "jpg", "jpeg", "gif", "webp", "bmp", "ico", "avif"].includes(ext) ? "raster" : null;
}

/**
 * 图片对比要取哪几侧：新增（`A`、untracked）只看新的，删除（`D`）只看旧的，其余（修改、重命名、类型变化）前后都看。
 */
export function imageSides(file: ChangeFile): { old: boolean; new: boolean } {
  const status = fileStatus(file);
  if (status === "A" || status === "??") return { old: false, new: true };
  if (status === "D") return { old: true, new: false };
  return { old: true, new: true };
}

/** 显示的增删数：二进制写 `bin`（null），没算出来同样 null。 */
export function lineCounts(file: Pick<ChangeFile, "additions" | "deletions" | "binary">): { add: number; del: number } | null {
  if (file.binary || file.additions === null || file.deletions === null) return null;
  return { add: file.additions, del: file.deletions };
}

/**
 * 整页顶部的增删合计（crew-rs#441）：未提交的改动是列出的所有文件（未暂存 + 已暂存）的 numstat 之和；看提交时
 * 用后端给的这个提交的合计（`--shortstat`，与文件表同为相对第一个父提交，且不受文件表截到 200 条的影响）。
 * 后端标了截断的文件照样按它给的 numstat 计，不看画出来的 diff 行数。二进制文件没有行数，不计入、另数出来；
 * 不是二进制但后端没算出行数的（读取预算用完、太大）同样不计入、另数出来，供旁边注明。
 */
export interface LineTotals {
  add: number;
  del: number;
  /** 不计入合计的二进制文件数。 */
  binary: number;
  /** 不是二进制、但没有行数而不计入的文件数。 */
  uncounted: number;
}

export function lineTotals(
  files: readonly Pick<ChangeFile, "additions" | "deletions" | "binary">[],
  commit: Pick<ChangeCommit, "insertions" | "deletions"> | null = null,
): LineTotals {
  const totals: LineTotals = { add: 0, del: 0, binary: 0, uncounted: 0 };
  for (const file of files) {
    const counts = lineCounts(file);
    if (counts !== null) {
      totals.add += counts.add;
      totals.del += counts.del;
    } else if (file.binary) totals.binary += 1;
    else totals.uncounted += 1;
  }
  if (commit !== null) {
    totals.add = commit.insertions;
    totals.del = commit.deletions;
  }
  return totals;
}

/** 合计旁的一条说明（组件按它选句子、填数字）。 */
export type TotalsNote =
  | { kind: "binary"; n: number }
  | { kind: "uncounted"; n: number }
  /** 未提交的文件表被后端截断：合计只算了前 `n` 个列出的文件，是下限。 */
  | { kind: "partial"; n: number }
  /** 提交的文件表被截断：行数合计是后端的全量，但二进制只在前 `n` 个列出的文件里数。 */
  | { kind: "partial-binary"; n: number };

/**
 * 合计要不要加「+」（下限）、旁边出哪些说明（crew-rs#441 评审 P1-1、P2-1）。未提交的文件表截到 200 条时
 * （`files_truncated`），合计只算列出的那些，按下限显示；提交用的是后端全量的合计，不加「+」，只说明二进制是在
 * 列出的文件里数的。有任何一条说明，组件就画说明图标。
 */
export function totalsNotes(
  totals: LineTotals,
  listing: { truncated: boolean; listed: number; commit: boolean },
): { lowerBound: boolean; notes: TotalsNote[] } {
  const notes: TotalsNote[] = [];
  if (listing.truncated && !listing.commit) notes.push({ kind: "partial", n: listing.listed });
  if (totals.binary > 0) notes.push({ kind: "binary", n: totals.binary });
  if (totals.uncounted > 0) notes.push({ kind: "uncounted", n: totals.uncounted });
  if (listing.truncated && listing.commit) notes.push({ kind: "partial-binary", n: listing.listed });
  return { lowerBound: listing.truncated && !listing.commit, notes };
}

/**
 * 列出了几个文件（按路径去重）：同一路径既已暂存又未暂存时文件表里有两行，而概要栏的「{n} files」是 git status
 * 的路径数，截断说明里的 N 要和它同一口径（crew-rs#441 评审 P2-3）。
 */
export function listedPaths(files: readonly Pick<ChangeFile, "path">[]): number {
  return new Set(files.map((file) => file.path)).size;
}
