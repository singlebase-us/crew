// mock 的 worktree 改动（crew-rs#327，ADR 0011 §3.6 的 JSON 形状；开发专用，正式构建不带）。
//
// 地址栏 `?mockChanges=1` 打开；不开时 `/api/changes*` 照真 `crew serve` 今天的样子回 404，界面显示「不可用」。
// 对着 `scenario.ts` 的在岗实例（acme 修 rate limiter）：
// - m2 be-dev：worktree `.crew/worktrees/rate-limiter`，分支 `fix/rate-limiter`，未提交的改动是两个文件
//   （`src/acme_api/rate_limit.py`、`tests/test_rate_limit.py`），历史 = 项目的 40 个主线提交；
// - m1 commander、m3 reviewer、m4 qa：项目自己的检出（`checkout`），干净。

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
import { ROOT } from "./scenario.ts";

export const CHANGES_ON = new URLSearchParams(globalThis.location?.search ?? "").get("mockChanges") === "1";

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

// ---- 未提交的改动（m2 be-dev）----

const RATE_LIMIT = "src/acme_api/rate_limit.py";
const RATE_LIMIT_TEST = "tests/test_rate_limit.py";

const M2_FILES: ChangeFile[] = [file(RATE_LIMIT, "M", "M", false, 16, 6), file(RATE_LIMIT_TEST, "M", "M", false, 25, 1)];

// ---- 历史 ----

const SUBJECTS = [
  "fix(auth): reject expired session tokens",
  "feat(api): add /v1/usage endpoint",
  "test(api): cover the rate limiter window reset",
  "docs: document the rate limit headers",
  "refactor(api): extract the token bucket into rate_limit.py",
  "fix(api): return 429 with Retry-After",
  "feat(api): structured request logging",
  "chore: bump fastapi to 0.121",
  "fix(db): close the pool on shutdown",
  "test(auth): cover refresh token rotation",
];
const AUTHORS = ["be-dev", "reviewer", "qa", "commander"];
const ORDER = Array.from({ length: 40 }, (_, i) => `M${i}`);
const id = (name: string) => sha(`main-${name}`);
const PROJECT_LOG: ChangeCommit[] = ORDER.map((name, i) => {
  const n = Number(name.slice(1));
  const next = n < 39 ? [id(`M${n + 1}`)] : [];
  return commit(`main-${name}`, `${SUBJECTS[n % SUBJECTS.length]}${n >= SUBJECTS.length ? ` (#${420 - n})` : ""}`, 300 + i * 190, AUTHORS[n % AUTHORS.length] ?? "dev", 1 + (n % 4), 5 + ((n * 37) % 120), (n * 13) % 40, next);
});

const POOL = ["src/acme_api/app.py", "src/acme_api/auth.py", RATE_LIMIT, "tests/test_rate_limit.py", "tests/test_auth.py", "README.md", "pyproject.toml"];

function filesOf(c: ChangeCommit): ChangeFile[] {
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
  const counted = summary.state === "ok" || summary.state === "unborn";
  return { summary: { ...summary, files: counted ? new Set(files.map((f) => f.path)).size : null }, files, log };
}

const ENTRIES: Entry[] = [
  entry({ address: "m1", name: "commander", branch: "main", cwd: ROOT, kind: "checkout", state: "ok", reason: null }, [], PROJECT_LOG),
  entry(
    { address: "m2", name: "be-dev", branch: "fix/rate-limiter", cwd: `${ROOT}/.crew/worktrees/rate-limiter`, kind: "worktree", state: "ok", reason: null },
    M2_FILES,
    PROJECT_LOG,
  ),
  entry({ address: "m3", name: "reviewer", branch: "main", cwd: ROOT, kind: "checkout", state: "ok", reason: null }, [], PROJECT_LOG),
  entry({ address: "m4", name: "qa", branch: "main", cwd: ROOT, kind: "checkout", state: "ok", reason: null }, [], PROJECT_LOG),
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

const RATE_LIMIT_HUNK = hunk(41, 41, "def allow(self, key: str, now: float | None = None) -> bool:", [
  '     def allow(self, key: str, now: float | None = None) -> bool:',
  "         now = time.monotonic() if now is None else now",
  "-        if now - self._started >= self.window:",
  "-            self._started = now",
  "+        if now - self._started >= self.window:",
  "+            # New window: drop every bucket from the old one, otherwise",
  "+            # the first requests after a reset are rejected.",
  "+            self._started = now",
  "+            self._hits.clear()",
  "         hits = self._hits.setdefault(key, [])",
  "-        if len(hits) >= self.limit:",
  "-            return False",
  "-        hits.append(now)",
  "-        return True",
  "+        # Keep only the hits inside the current window.",
  "+        hits[:] = [t for t in hits if now - t < self.window]",
  "+        if len(hits) >= self.limit:",
  "+            return False",
  "+        hits.append(now)",
  "+        return True",
  "+",
  "+    def remaining(self, key: str, now: float | None = None) -> int:",
  "+        now = time.monotonic() if now is None else now",
  "+        hits = [t for t in self._hits.get(key, []) if now - t < self.window]",
  "+        return max(0, self.limit - len(hits))",
]);

const RATE_LIMIT_TEST_HUNK = hunk(34, 34, "def test_window_reset(limiter, clock):", [
  " def test_window_reset(limiter, clock):",
  '     for _ in range(3):',
  '         assert limiter.allow("api", clock.now)',
  "-    clock.advance(60)",
  "+    # Regression: the bucket from the old window used to stay full,",
  "+    # so the first request after a reset was rejected.",
  "+    clock.advance(61)",
  '+    assert limiter.allow("api", clock.now)',
  '+    assert limiter.allow("api", clock.now)',
  '+    assert limiter.allow("api", clock.now)',
  '+    assert limiter.remaining("api", clock.now) == 0',
  "+",
  "+",
  "+def test_remaining_reports_the_current_window(limiter, clock):",
  '+    assert limiter.remaining("api", clock.now) == 3',
  '+    assert limiter.allow("api", clock.now)',
  '+    assert limiter.remaining("api", clock.now) == 2',
  "+",
  "+    clock.advance(61)",
  '+    assert limiter.remaining("api", clock.now) == 3',
  "+",
  "+",
  "+def test_buckets_are_independent(limiter, clock):",
  '+    assert limiter.allow("api", clock.now)',
  '+    assert limiter.remaining("api", clock.now) == 2',
  '+    assert limiter.remaining("web", clock.now) == 3',
  "+",
  "+    clock.advance(61)",
  '+    assert limiter.remaining("web", clock.now) == 3',
]);

const DIFFS: Record<string, (staged: boolean) => FileDiff> = {
  [RATE_LIMIT]: (staged) =>
    counted(RATE_LIMIT, null, staged ? [RATE_LIMIT_HUNK] : [RATE_LIMIT_HUNK]),
  [RATE_LIMIT_TEST]: () => counted(RATE_LIMIT_TEST, null, [RATE_LIMIT_TEST_HUNK]),
};

export function fileDiff(address: string, path: string, commitSha: string | null, staged: boolean): FileDiff | null {
  const found = find(address);
  if (found === undefined) return null;
  if (commitSha !== null) {
    const c = found.log?.find((entry) => entry.sha === commitSha);
    const entryFile = c === undefined ? undefined : filesOf(c).find((f) => f.path === path);
    if (entryFile === undefined) return null;
    if (entryFile.binary) return counted(path, commitSha, [], { binary: true, size: 48_213, additions: 0, deletions: 0 });
    const lines = entryFile.additions ?? 0;
    const removed = entryFile.deletions ?? 0;
    if (entryFile.x === "A") return added(path, commitSha, lines, (i) => `line ${i + 1} of ${path}`);
    return counted(path, commitSha, [
      hunk(10, 10, "def handle(request: Request) -> Response:", [
        "     address = request.path_params",
        ...Array.from({ length: removed }, (_, i) => `-    legacy_${i}(address)`),
        ...Array.from({ length: lines }, (_, i) => `+    next_${i}(address)`),
        "     return json(200, body)",
      ]),
    ]);
  }
  const entryFile = found.files.find((f) => f.path === path && f.staged === staged);
  if (entryFile === undefined) return null;
  if (entryFile.binary) return counted(path, null, [], { binary: true, size: 183_421, additions: 0, deletions: 0 });
  return DIFFS[path]?.(staged) ?? null;
}

/** 图片某一侧的字节（`/image?side=old|new`）：这个场景里没有图片改动。 */
export function imageSide(_address: string, _path: string, _side: "old" | "new", _commitSha: string | null, _staged: boolean): ImageBlob | null {
  return null;
}
