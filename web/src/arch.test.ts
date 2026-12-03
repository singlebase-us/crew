// 前端模块的依赖方向（PLAN §4.26「前端模块边界」，DESIGN 第 28 条）：用户 2026-11-30「正在往一个 ADE 的
// 软件形态进行开发，开发的时候必定要注意模块之间的耦合性」。这里把 §4.26 的依赖方向表写成检查：
//
// 1. 方向：读 `web/src/**/*.{ts,tsx}`（不含测试）的相对 import，按 `RULES` 判定；
// 2. 传递：工作区、按键分发、会话服务（`TRANSITIVE`）按文件追到底，转手 re-export 也绕不过去；
// 3. 成环：目录之间不许成环（`term/session/` 算在 `term/` 里）；
// 4. 唯一入口：`keys/` 以外不碰键盘 / 滚轮事件，`term/session/` 以外不碰 WebSocket 与 xterm 的值，`api/` 以外
//    不碰 `window.__TAURI__`；
//    任何地方都不许动态 `import()`（AGENTS.md：不拆 chunk）。
//
// 现有的环写进 `EXCEPTIONS`，每条带理由；它只豁免成环，不豁免方向规则。例外表必须与 PLAN §4.26
// 「例外表」那一行逐条一致（这里读 PLAN 比对）：要加一条，先改 PLAN，按 AGENTS.md 要 Commander 同意。
// 表里的边在代码里没了，测试也失败（提醒你两边一起删）。
//
// 判定逻辑是纯函数，下半部分先用造出来的文件表单测（每种违规、每种绕过写法各一条），再对真实代码跑。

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

/**
 * 按文件追传递依赖的模块：从这里出发能走到的每个文件，所在模块都要在它自己的 `only` 里。直接边合法、
 * 经别的模块转手（re-export、再 import）走到禁区的也算违规。
 */
const TRANSITIVE: readonly string[] = ["workspace/model", "workspace/registry", "workspace/view", "keys", "term/session"];

/** 现有的环（模块级的边），每条带理由。只豁免成环；必须与 PLAN §4.26 的例外清单一致。 */
const EXCEPTIONS: Readonly<Record<string, string>> = {
  "widgets -> pages": "widgets/docSave.ts 用 pages/StaffPage 的 Tab 类型给全局保存登记（PLAN §4.14 的分工之前就有）",
  "widgets -> shell": "widgets/DocPane.tsx 用 shell 的 Dialog 与 Toast；shell 又用 widgets 的 Failure、dirty",
};

interface Source {
  file: string;
  text: string;
}

/** 去掉注释（说明文字里提到 `new WebSocket` 之类不算）。字符串里的 `//`（如 `ws://`）前面不是空白，留着。 */
function code(text: string): string {
  return text.replace(/\/\*[\s\S]*?\*\//gu, "").replace(/(^|\s)\/\/.*$/gmu, "$1");
}

/** 入口检查：(规则, 只许出现在哪个模块, 说明)。 */
const ENTRY_RULES: readonly { pattern: RegExp; home: string | null; what: string }[] = [
  // 全局按键：字面量事件名、属性赋值、算出来的事件名（查不了，一律不许）。
  { pattern: /addEventListener\(\s*["'](?:keydown|keyup|keypress|wheel)["']/u, home: "keys", what: "key / wheel listener outside keys/" },
  { pattern: /\bon(?:keydown|keyup|keypress|wheel)\s*=(?!=)/u, home: "keys", what: "key / wheel handler property outside keys/" },
  { pattern: /addEventListener\(\s*[^"'\s]/u, home: "keys", what: "addEventListener with a computed event name outside keys/" },
  // 终端连接：WebSocket 一律只在会话服务里（`new window.WebSocket`、取别名都算）；xterm 只许 `import type`。
  { pattern: /\bWebSocket\b/u, home: "term/session", what: "WebSocket outside term/session/" },
  { pattern: /^\s*(?:import|export)\s+(?!type\s)[^;]*?["']@xterm\//mu, home: "term/session", what: "value import from @xterm outside term/session/" },
  { pattern: /^\s*import\s+["']@xterm\//mu, home: "term/session", what: "value import from @xterm outside term/session/" },
  // 外壳的 IPC（PLAN §4.31.1）：`window.__TAURI__` 只在 `api/`（`api/ipc.ts`）里碰。
  { pattern: /__TAURI__/u, home: "api", what: "__TAURI__ outside api/ (use api/ipc.ts)" },
  // 动态 import：会被并进同一个 chunk，方向检查也看不见（AGENTS.md：不拆 chunk）。
  { pattern: /\bimport\s*\(/u, home: null, what: "dynamic import() (AGENTS.md)" },
];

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
  /** 方向违规（直接的与传递的）与解析不了的 import，每条一行。 */
  violations: string[];
  /** 目录之间的环（去掉例外之后），每个是模块序列。 */
  cycles: string[][];
  /** 例外表里、但代码里已经没有的边。 */
  stale: string[];
  /** 入口检查（按键、WebSocket / xterm、动态 import）。 */
  entryPoints: string[];
}

function check(sources: readonly Source[], exceptions: Readonly<Record<string, string>>): Report {
  const files = new Set(sources.map((source) => source.file));
  const violations: string[] = [];
  const groupEdges = new Set<string>();
  const entryPoints: string[] = [];
  const graph = new Map<string, string[]>();
  for (const source of sources) {
    const from = moduleOf(source.file);
    const body = code(source.text);
    for (const rule of ENTRY_RULES) {
      if (rule.home !== from && rule.pattern.test(body)) entryPoints.push(`${source.file}: ${rule.what}`);
    }
    const targets: string[] = [];
    for (const target of importsOf(source, files)) {
      if (target.startsWith("?")) {
        violations.push(`${source.file} -> ${target.slice(1)}: cannot resolve the import`);
        continue;
      }
      targets.push(target);
      const to = moduleOf(target);
      if (to === from) continue;
      // 例外只豁免成环，不豁免方向：加一条例外也救不了一条禁止的 import。
      if (!allowed(RULES[from] ?? DEFAULT_RULE, to, target)) {
        violations.push(`${source.file} -> ${target}: ${from} may not import ${to} (PLAN §4.26)`);
      }
      const a = groupOf(from);
      const b = groupOf(to);
      if (a !== b) groupEdges.add(`${a} -> ${b}`);
    }
    graph.set(source.file, targets);
  }
  violations.push(...transitiveViolations(sources, graph));
  const stale = Object.keys(exceptions).filter((edge) => {
    const [a, b] = edge.split(" -> ");
    return !groupEdges.has(`${groupOf(a ?? "")} -> ${groupOf(b ?? "")}`);
  });
  const kept = [...groupEdges].filter((edge) => !(edge in exceptions));
  return { violations, cycles: findCycles(kept), stale, entryPoints };
}

/**
 * `TRANSITIVE` 里的文件按文件追到底，只报经别的文件转手才走到的禁区（直接的已经在方向检查里报了）。
 * 走到禁区的第一个文件就报、不再往下追：越界之后能走到的一大片只会把真正的那一处淹没。
 */
function transitiveViolations(sources: readonly Source[], graph: ReadonlyMap<string, readonly string[]>): string[] {
  const found: string[] = [];
  for (const source of sources) {
    const start = moduleOf(source.file);
    if (!TRANSITIVE.includes(start)) continue;
    const rule = RULES[start] ?? DEFAULT_RULE;
    const inBounds = (file: string) => moduleOf(file) === start || allowed(rule, moduleOf(file), file);
    // 广度优先，记下每个文件是从哪个文件走到的，报的时候给出路径。
    const via = new Map<string, string>([[source.file, ""]]);
    const queue = [source.file];
    while (queue.length > 0) {
      const file = queue.shift() ?? "";
      for (const next of graph.get(file) ?? []) {
        if (via.has(next)) continue;
        via.set(next, file);
        if (inBounds(next)) {
          queue.push(next);
          continue;
        }
        if (file === source.file) continue;
        const path: string[] = [];
        for (let at = file; at !== source.file; at = via.get(at) ?? source.file) path.unshift(at);
        found.push(`${source.file} reaches ${next} via ${path.join(" -> ")}: ${start} may not depend on ${moduleOf(next)} (PLAN §4.26)`);
      }
    }
  }
  return found;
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

/**
 * PLAN §4.26 里「例外表」那一行列出的边（`a → b`，按出现顺序）。找不到 §4.26 或那一行时返回 `null`。
 */
function planExceptions(plan: string): string[] | null {
  const start = plan.indexOf("\n### 4.26 ");
  if (start < 0) return null;
  const end = plan.indexOf("\n### ", start + 1);
  const section = plan.slice(start, end < 0 ? undefined : end);
  const line = section.split("\n").find((entry) => /^- 例外表/u.test(entry));
  if (line === undefined) return null;
  return [...line.matchAll(/`([\w./-]+) → ([\w./-]+)`/gu)].map((match) => `${match[1]} -> ${match[2]}`);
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

test("bypass: an exception does not excuse a forbidden direction", () => {
  const report = check(
    [src("workspace/view/W.tsx", "../../pages/P"), src("pages/P.tsx")],
    { "workspace/view -> pages": "trying to sneak it in" },
  );
  assert.deepEqual(report.violations, ["workspace/view/W.tsx -> pages/P.tsx: workspace/view may not import pages (PLAN §4.26)"]);
});

test("bypass: re-exporting through an allowed module is caught transitively", () => {
  const report = check(
    [
      { file: "workspace/view/W.tsx", text: 'export { StaffPage } from "../../widgets/launder";' },
      { file: "widgets/launder.ts", text: 'export { StaffPage } from "../pages/StaffPage";' },
      src("pages/StaffPage.tsx"),
    ],
    {},
  );
  assert.deepEqual(report.violations, [
    "workspace/view/W.tsx reaches pages/StaffPage.tsx via widgets/launder.ts: workspace/view may not depend on pages (PLAN §4.26)",
  ]);
});

test("bypass: dynamic import() fails anywhere", () => {
  const report = check(
    [{ file: "workspace/view/W.tsx", text: 'const load = () => import("../../pages/StaffPage");' }, src("pages/StaffPage.tsx")],
    {},
  );
  assert.deepEqual(report.entryPoints, ["workspace/view/W.tsx: dynamic import() (AGENTS.md)"]);
});

test("bypass: key handlers by property, keyup / keypress and computed event names fail outside keys/", () => {
  const report = check(
    [
      { file: "shell/a.ts", text: "window.onkeydown = () => {};" },
      { file: "shell/b.ts", text: 'document.addEventListener("keyup", f);' },
      { file: "shell/c.ts", text: "const type = 'keydown';\nwindow.addEventListener(type, f);" },
      { file: "shell/d.tsx", text: "<div onKeyDown={f} />; if (el.onwheel == null) {}" },
      { file: "keys/useKeyDispatch.ts", text: 'window.addEventListener("keydown", f); window.onwheel = g;' },
    ],
    {},
  );
  assert.deepEqual(report.entryPoints, [
    "shell/a.ts: key / wheel handler property outside keys/",
    "shell/b.ts: key / wheel listener outside keys/",
    "shell/c.ts: addEventListener with a computed event name outside keys/",
  ]);
});

test("bypass: WebSocket and xterm values stay in term/session/; type imports and comments are fine", () => {
  const report = check(
    [
      { file: "term/a.ts", text: 'import { Terminal as X } from "@xterm/xterm";\nnew X({});' },
      { file: "term/b.ts", text: "const s = new window.WebSocket(url);" },
      { file: "term/c.ts", text: 'import type { ITheme } from "@xterm/xterm";\n// 连接在 new WebSocket 那边\n/* new Terminal */' },
      { file: "term/session/S.ts", text: 'import { Terminal } from "@xterm/xterm";\nimport "@xterm/xterm/css/xterm.css";\nnew WebSocket(u);' },
    ],
    {},
  );
  assert.deepEqual(report.entryPoints, [
    "term/a.ts: value import from @xterm outside term/session/",
    "term/b.ts: WebSocket outside term/session/",
  ]);
});

test("the exception list is read from PLAN §4.26", () => {
  const plan = "# x\n### 4.25 y\n- 例外表：`a → b`\n### 4.26 WK\n文字\n- 例外表（与测试一致）：`widgets → pages`（理由）、`rowActions.ts → shell`（理由）\n### 4.27 z\n";
  assert.deepEqual(planExceptions(plan), ["widgets -> pages", "rowActions.ts -> shell"]);
  assert.equal(planExceptions("### 4.26 WK\n没有那一行\n"), null);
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
  // 一次列出全部问题：violations = 方向违规（含转手），cycles = 目录成环（拆开环；例外只能删），
  // entryPoints = 按键监听 / 终端连接 / 动态 import 放错了地方，stale = 代码里已经没有的例外（两边一起删）。
  assert.deepEqual(check(readSources(), EXCEPTIONS), { violations: [], cycles: [], stale: [], entryPoints: [] });
});

test("EXCEPTIONS matches the exception list in PLAN §4.26 (adding one means changing PLAN first)", () => {
  const plan = readFileSync(fileURLToPath(new URL("../../docs/PLAN.md", import.meta.url)), "utf8");
  assert.deepEqual(planExceptions(plan)?.sort(), Object.keys(EXCEPTIONS).sort());
});
