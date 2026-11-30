// 前端模块的依赖方向（PLAN §4.26「前端模块边界」，DESIGN 第 28 条）：用户 2026-11-30「正在往一个 ADE 的
// 软件形态进行开发，开发的时候必定要注意模块之间的耦合性」。这里把 §4.26 的依赖方向表写成检查：
//
// 1. 方向：读 `web/src/**/*.{ts,tsx}`（不含测试）的相对 import，按 `RULES` 判定；
// 2. 成环：目录之间不许成环（`term/session/` 算在 `term/` 里）；
// 3. 唯一入口：`keys/` 以外不挂 `keydown` / `wheel` 监听，`term/session/` 以外不 `new WebSocket` /
//    `new Terminal`。
//
// 现有的环写进 `EXCEPTIONS`，每条带理由。例外表只能删不能加：表里的边在代码里没了，测试失败（提醒你
// 删掉这一条）；条数超过 `FROZEN` 也失败——要加例外，先改 PLAN §4.26 并取得 Commander 同意。
//
// 判定逻辑是纯函数，下半部分先用造出来的文件表单测（违规、例外、成环），再对真实代码跑一遍。

import assert from "node:assert/strict";
import { readdirSync, readFileSync } from "node:fs";
import { posix } from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";

/** 文件（相对 `web/src`，`/` 分隔）→ 模块。 */
function moduleOf(file: string): string {
  const parts = file.split("/");
  if (parts.length === 1) return file === "App.tsx" || file === "main.tsx" ? "app" : file;
  const [top, second] = parts;
  if (top === "term" && second === "session") return "term/session";
  if (top === "workspace") return second === "registry.ts" ? "workspace/registry" : `workspace/${second}`;
  return top ?? file;
}

/** 成环检查用的分组：`term/session/` 与 `term/` 是同一行（PLAN 表里写作「`term/`（含 `session/`）」）。 */
function groupOf(module: string): string {
  return module === "term/session" ? "term" : module;
}

/** `only`：只许 import 这些（模块名，或 `shell/theme.ts` 这样的单个文件）；`never`：这些以外都行。 */
type Rule = { only: readonly string[] } | { never: readonly string[] };

const TERM_ALLOWED = ["api", "i18n", "widgets", "editor", "shell/theme.ts"];

const RULES: Readonly<Record<string, Rule>> = {
  "workspace/model": { only: [] },
  "workspace/registry": { only: ["workspace/model"] },
  "workspace/view": { only: ["workspace/model", "workspace/registry", "keys", "i18n", "widgets"] },
  panes: {
    only: ["workspace/registry", "workspace/model", "pages", "term", "term/session", "flow", "api", "i18n", "widgets", "shell"],
  },
  term: { only: ["term/session", ...TERM_ALLOWED] },
  "term/session": { only: ["term", ...TERM_ALLOWED] },
  keys: { only: [] },
  app: { never: [] },
};

/** 其余模块（pages、flow、shell、widgets、editor、api、i18n、根目录的文件）：现有依赖照旧，不许碰工作区的视图与注册表、面板、会话服务和按键分发。 */
const DEFAULT_RULE: Rule = { never: ["workspace/view", "workspace/registry", "panes", "term/session", "keys"] };

/** 现有的环（模块级的边），每条带理由。只能删不能加。 */
const EXCEPTIONS: Readonly<Record<string, string>> = {
  "widgets -> pages": "widgets/docSave.ts 用 pages/StaffPage 的 Tab 类型给全局保存登记（PLAN §4.14 的分工之前就有）",
  "widgets -> shell": "widgets/DocPane.tsx 用 shell 的 Dialog 与 Toast；shell 又用 widgets 的 Failure、dirty",
  "rowActions.ts -> shell": "rowActions.ts 组装右键菜单项，用 shell/ContextMenu 的类型；shell/Instances 又调 rowActions",
};
/** 例外表建立时的条数（WK1，2026-11-30）。只许往小改。 */
const FROZEN = 3;

const ONLY_IN_KEYS = /addEventListener\(\s*["'](?:keydown|wheel)["']/u;
const ONLY_IN_SESSION = /new\s+(?:WebSocket|Terminal)\(/u;

interface Source {
  file: string;
  text: string;
}

const IMPORT = /^\s*(?:import|export)\s+(?:[^"';]*?\s+from\s+)?["'](\.[^"']+)["']/gmu;

/** 一个文件里的相对 import，解析成 `web/src` 下的文件；解析不了的原样带 `?` 前缀返回。 */
function importsOf(source: Source, files: ReadonlySet<string>): string[] {
  const found: string[] = [];
  for (const match of source.text.matchAll(IMPORT)) {
    const spec = match[1] ?? "";
    const base = posix.normalize(posix.join(posix.dirname(source.file), spec));
    if (/\.(css|json|svg)$/u.test(base)) continue;
    const candidates = /\.tsx?$/u.test(base) ? [base] : [`${base}.ts`, `${base}.tsx`, `${base}/index.ts`, `${base}/index.tsx`];
    found.push(candidates.find((candidate) => files.has(candidate)) ?? `?${base}`);
  }
  return found;
}

function allowed(rule: Rule, targetModule: string, targetFile: string): boolean {
  if ("never" in rule) return !rule.never.includes(targetModule);
  return rule.only.includes(targetModule) || rule.only.includes(targetFile);
}

interface Report {
  /** 方向违规与解析不了的 import，每条一行。 */
  violations: string[];
  /** 目录之间的环（去掉例外之后），每个是模块序列。 */
  cycles: string[][];
  /** 例外表里、但代码里已经没有的边。 */
  stale: string[];
  /** `keys/` 以外的按键监听、`term/session/` 以外的 WebSocket / Terminal。 */
  entryPoints: string[];
}

function check(sources: readonly Source[], exceptions: Readonly<Record<string, string>>): Report {
  const files = new Set(sources.map((source) => source.file));
  const violations: string[] = [];
  const groupEdges = new Set<string>();
  const entryPoints: string[] = [];
  for (const source of sources) {
    const from = moduleOf(source.file);
    if (from !== "keys" && ONLY_IN_KEYS.test(source.text)) entryPoints.push(`${source.file}: keydown / wheel listener outside keys/`);
    if (from !== "term/session" && ONLY_IN_SESSION.test(source.text)) {
      entryPoints.push(`${source.file}: new WebSocket / new Terminal outside term/session/`);
    }
    for (const target of importsOf(source, files)) {
      if (target.startsWith("?")) {
        violations.push(`${source.file} -> ${target.slice(1)}: cannot resolve the import`);
        continue;
      }
      const to = moduleOf(target);
      if (to === from) continue;
      const edge = `${from} -> ${to}`;
      const rule = RULES[from] ?? DEFAULT_RULE;
      if (!allowed(rule, to, target) && !(edge in exceptions)) {
        violations.push(`${source.file} -> ${target}: ${from} may not import ${to} (PLAN §4.26)`);
      }
      const a = groupOf(from);
      const b = groupOf(to);
      if (a !== b) groupEdges.add(`${a} -> ${b}`);
    }
  }
  const stale = Object.keys(exceptions).filter((edge) => {
    const [a, b] = edge.split(" -> ");
    return !groupEdges.has(`${groupOf(a ?? "")} -> ${groupOf(b ?? "")}`);
  });
  const kept = [...groupEdges].filter((edge) => !(edge in exceptions));
  return { violations, cycles: findCycles(kept), stale, entryPoints };
}

/** 有向图里的环（每个强连通分量给出一条环路径）。 */
function findCycles(edges: readonly string[]): string[][] {
  const next = new Map<string, string[]>();
  for (const edge of edges) {
    const [a, b] = edge.split(" -> ");
    if (a === undefined || b === undefined) continue;
    next.set(a, [...(next.get(a) ?? []), b]);
  }
  const cycles: string[][] = [];
  const done = new Set<string>();
  const path: string[] = [];
  const onPath = new Set<string>();
  const visit = (node: string) => {
    if (onPath.has(node)) {
      cycles.push([...path.slice(path.indexOf(node)), node]);
      return;
    }
    if (done.has(node)) return;
    onPath.add(node);
    path.push(node);
    for (const target of next.get(node) ?? []) visit(target);
    path.pop();
    onPath.delete(node);
    done.add(node);
  };
  for (const node of [...next.keys()].sort()) visit(node);
  return cycles;
}

// ---- 判定逻辑的单测（造出来的文件表）----

const src = (file: string, ...imports: string[]): Source => ({
  file,
  text: imports.map((spec) => `import { x } from "${spec}";`).join("\n"),
});

test("moduleOf: workspace parts, the session service and root files are their own modules", () => {
  assert.equal(moduleOf("workspace/model/tree.ts"), "workspace/model");
  assert.equal(moduleOf("workspace/registry.ts"), "workspace/registry");
  assert.equal(moduleOf("workspace/view/Workspace.tsx"), "workspace/view");
  assert.equal(moduleOf("term/session/TermSessions.ts"), "term/session");
  assert.equal(moduleOf("term/TermPane.tsx"), "term");
  assert.equal(moduleOf("App.tsx"), "app");
  assert.equal(moduleOf("rowActions.ts"), "rowActions.ts");
});

test("a view importing a page is a violation; a page importing model types is fine", () => {
  const report = check(
    [
      src("workspace/view/Workspace.tsx", "../model/sheets", "../../pages/StaffPage"),
      src("workspace/model/sheets.ts"),
      src("pages/StaffPage.tsx", "../workspace/model/sheets"),
    ],
    {},
  );
  assert.deepEqual(report.violations, [
    "workspace/view/Workspace.tsx -> pages/StaffPage.tsx: workspace/view may not import pages (PLAN §4.26)",
  ]);
  assert.deepEqual(report.cycles, []);
});

test("term may import shell/theme.ts but not the rest of shell; pages may not reach the session service", () => {
  const report = check(
    [
      src("term/TermPane.tsx", "../shell/theme", "./session/TermSessions"),
      src("term/other.ts", "../shell/Toast"),
      src("term/session/TermSessions.ts", "../size"),
      src("term/size.ts"),
      src("shell/theme.ts"),
      src("shell/Toast.tsx"),
      src("pages/SettingsPage.tsx", "../term/TermPane", "../term/session/TermSessions"),
    ],
    {},
  );
  assert.deepEqual(report.violations, [
    "term/other.ts -> shell/Toast.tsx: term may not import shell (PLAN §4.26)",
    "pages/SettingsPage.tsx -> term/session/TermSessions.ts: pages may not import term/session (PLAN §4.26)",
  ]);
  // term ↔ term/session 是同一组，不算环。
  assert.deepEqual(report.cycles, []);
});

test("a cycle between directories fails unless one of its edges is an exception", () => {
  const files = [src("widgets/a.ts", "../pages/b"), src("pages/b.ts", "../widgets/a")];
  assert.deepEqual(check(files, {}).cycles, [["pages", "widgets", "pages"]]);
  const excepted = check(files, { "widgets -> pages": "reason" });
  assert.deepEqual(excepted.cycles, []);
  assert.deepEqual(excepted.stale, []);
});

test("an exception whose edge is gone from the code is reported as stale", () => {
  const report = check([src("widgets/a.ts")], { "widgets -> pages": "reason" });
  assert.deepEqual(report.stale, ["widgets -> pages"]);
});

test("keydown / wheel listeners belong in keys/, WebSocket and Terminal in term/session/", () => {
  const report = check(
    [
      { file: "keys/useKeyDispatch.ts", text: 'window.addEventListener("keydown", f);' },
      { file: "flow/fullscreen.ts", text: 'window.addEventListener("keydown", f);' },
      { file: "term/TermPane.tsx", text: "const s = new WebSocket(url);" },
      { file: "term/session/TermSessions.ts", text: "const s = new WebSocket(url); new Terminal({});" },
      { file: "shell/x.ts", text: "el.addEventListener('wheel', f, { passive: false });" },
    ],
    {},
  );
  assert.deepEqual(report.entryPoints, [
    "flow/fullscreen.ts: keydown / wheel listener outside keys/",
    "term/TermPane.tsx: new WebSocket / new Terminal outside term/session/",
    "shell/x.ts: keydown / wheel listener outside keys/",
  ]);
});

test("an import that does not resolve is reported instead of skipped", () => {
  assert.deepEqual(check([src("pages/a.ts", "./missing")], {}).violations, ["pages/a.ts -> pages/missing: cannot resolve the import"]);
});

// ---- 对真实代码 ----

function readSources(): Source[] {
  const root = fileURLToPath(new URL(".", import.meta.url));
  const out: Source[] = [];
  const walk = (dir: string) => {
    for (const entry of readdirSync(posix.join(root, dir), { withFileTypes: true })) {
      const rel = dir === "" ? entry.name : `${dir}/${entry.name}`;
      if (entry.isDirectory()) walk(rel);
      else if (/\.tsx?$/u.test(entry.name) && !/\.test\.ts$/u.test(entry.name) && !entry.name.endsWith(".d.ts")) {
        out.push({ file: rel, text: readFileSync(posix.join(root, rel), "utf8") });
      }
    }
  };
  walk("");
  return out;
}

test("web/src follows the dependency directions of PLAN §4.26", () => {
  // 一次列出全部问题：violations = 方向违规，cycles = 目录成环（拆开环；例外只能删），
  // entryPoints = 按键监听 / 终端连接放错了地方，stale = 代码里已经没有的例外（从 EXCEPTIONS 删掉）。
  assert.deepEqual(check(readSources(), EXCEPTIONS), { violations: [], cycles: [], stale: [], entryPoints: [] });
  assert.ok(Object.keys(EXCEPTIONS).length <= FROZEN, "the exception table can only shrink");
});
