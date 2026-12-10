// 前端模块的依赖方向（PLAN §4.26「前端模块边界」，DESIGN 第 28 条）：用户 2026-11-30「正在往一个 ADE 的
// 软件形态进行开发，开发的时候必定要注意模块之间的耦合性」。这里把 §4.26 的依赖方向表写成检查：
//
// 1. 方向：读 `web/src/**/*.{ts,tsx}`（不含测试）的相对 import，按 `RULES` 判定；
// 2. 传递：工作区、按键分发、会话服务（`TRANSITIVE`）按文件追到底，转手 re-export 也绕不过去；
// 3. 成环：目录之间不许成环（`term/session/` 算在 `term/` 里）；
// 4. 唯一入口：`keys/` 以外不碰键盘 / 滚轮事件，`term/session/` 以外不碰 WebSocket 与 xterm 的值，`api/` 以外
//    不碰 `window.__TAURI__`；
//    任何地方都不许动态 `import()`（AGENTS.md：不拆 chunk）。
// 5. 交互原语：菜单 / 提示 / 开关 / 标签页的 `role=` 不许自己写（PLAN §4.14「组件非必要不新建」：用已引入的
//    Radix 原语），只有自定义右键菜单一个例外；
// 6. 依赖：`package.json` 里不许出现成套组件库与会往页面注入 `<style>` 的 Radix 包（PLAN §2 的「不引入」）。
//
// 现有的环写进 `EXCEPTIONS`，每条带理由；它只豁免成环，不豁免方向规则。例外表必须与 PLAN §4.26
// 「例外表」那一行逐条一致（这里读 PLAN 比对）：要加一条，先改 PLAN，按 AGENTS.md 要 Commander 同意。
// 表里的边在代码里没了，测试也失败（提醒你两边一起删）。
//
// 7. 左栏淡出：在岗树里放不下的文字只减透明度，不许染成别的颜色、也不许留「…」。
//    `app.css` 的 `.faint.over` 是超限计数用的橙色，`FadeLine` 曾借用 `over`，淡出的 doing 整行
//    变成橙色（用户 2026-12-09 在真 app 里看到）；名字按钮上的 `text-overflow: ellipsis` 也曾
//    留在在岗行里。这条把两类回归一起拦住：标记类名从 `Instances.tsx` 现读（不写死），它出现在任何
//    写 `color` 的规则里就算违规；`.row .name` 这类共用规则上的 ellipsis 必须被更具体的在岗 `clip`
//    盖住，而且实例行与组头各要一条（只盖住一半，另一半的名字又会露出「…」）。
//
// 8. 悬停提示（用户 2026-12-09：「我们要有自己的 tooltip 组件」）：界面代码（`web/src`、`desktop/ui/src`，
//    不含测试与 `web/dev/`）不写原生 `title` 提示，提示只经 `widgets/Tooltip.tsx` 的 `Hint`（不在 React 树
//    里的 DOM 用 `data-hint` / `widgets/pointerHint.ts`）。拦的写法见 `NATIVE_TITLES`。`<Modal title={…}>`、
//    `PaneTitleBar` 的 `title` 这类组件 prop 是弹层 / 面板标题，不是提示，不算；SVG 的 `<title>` 元素是图形
//    的可访问名称，也不算（写法是元素，不是属性，正则本来就不匹配）。没有例外表：要加例外先改 PLAN §4.14
//    「悬停提示」并取得 Commander 同意（同 role / svg 两张名单，只能删不能加）。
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

const TERM_ALLOWED = ["prefs", "api", "i18n", "widgets", "editor", "shell/theme.ts"];

const RULES: Readonly<Record<string, Rule>> = {
  "workspace/model": { only: [] },
  "workspace/registry": { only: ["workspace/model"] },
  "workspace/view": { only: ["workspace/model", "workspace/registry", "keys", "keymap", "i18n", "widgets"] },
  panes: {
    only: ["workspace/registry", "workspace/model", "pages", "term", "term/session", "flow", "api", "i18n", "widgets", "shell"],
  },
  term: { only: ["term/session", ...TERM_ALLOWED] },
  "term/session": { only: ["term", ...TERM_ALLOWED] },
  keys: { only: ["keymap"] },
  // 命令表、认键、有效键表（PLAN §4.39.6）：纯模块，不 import 别的目录（说明存英文原句，调用方 `t()`）。
  keymap: { only: [] },
  // app.toml 的字段表与写入队列（PLAN §4.36.4）：只认 `api/appConfig.ts` 的形状（`import type`），
  // IPC 的实例由 `main.tsx` 传进来。
  prefs: { only: ["api/appConfig.ts"] },
  // 主题的 token、选择与写入（ADR 0009 §3.13）：叶子层（同 `keymap/`），选择和文件都由调用方传进来。
  theme: { only: [] },
  app: { never: [] },
};

/** 其余模块（pages、flow、shell、widgets、editor、api、i18n、根目录的文件）：现有依赖照旧，不许碰工作区的视图与注册表、面板、会话服务和按键分发。 */
const DEFAULT_RULE: Rule = { never: ["workspace/view", "workspace/registry", "panes", "term/session", "keys"] };

/**
 * 按文件追传递依赖的模块：从这里出发能走到的每个文件，所在模块都要在它自己的 `only` 里。直接边合法、
 * 经别的模块转手（re-export、再 import）走到禁区的也算违规。
 */
const TRANSITIVE: readonly string[] = ["workspace/model", "workspace/registry", "workspace/view", "keys", "keymap", "theme", "term/session"];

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

/**
 * 自己写交互语义的 `role` 属性（PLAN §4.14）：这些语义由 Radix 原语给，自己写就绕过了它的键盘、
 * 焦点与读屏处理（`Tooltip` / `Switch` / `Tabs` / `DropdownMenu` / `ContextMenu`）。
 * 双引号、单引号、模板串、`{...}` 包裹，以及 `createElement("div", { role: "tab" })` 的写法都算。
 * 前面紧跟着 `[` 的是选择器里的属性选择（`closest("[role='tab']")`），不是写 role，不算。
 * 条件表达式（`role={cond ? "tab" : undefined}`）不在检查范围内：静态正则认得写法、认不得控制流。
 */
const HAND_ROLES =
  /(?<!\[)role(?:\s*[:=]\s*|\s*=\s*)\{?\s*["'`](tooltip|switch|tablist|tab|menu|menuitem)["'`]/gu;

/** 允许自己写菜单语义的文件。只许删不许加：加一条要先改 PLAN §4.14 并取得 Commander 同意。 */
const HAND_ROLE_EXCEPTIONS: readonly string[] = ["widgets/ContextMenu.tsx"];

/** 哪些文件里出现了手写的交互语义（`file: role="…"`，一条一行）。 */
function handRoles(sources: readonly Source[]): string[] {
  const found: string[] = [];
  for (const source of sources) {
    if (HAND_ROLE_EXCEPTIONS.includes(source.file)) continue;
    for (const match of code(source.text).matchAll(HAND_ROLES)) {
      found.push(`${source.file}: role="${match[1]}" (use the Radix primitive in web/src/widgets, PLAN §4.14)`);
    }
  }
  return found;
}

/**
 * 例外文件里还有没有写这些 role（`file: role="…"`）。例外留着、代码里却已经没有的，要两边一起删
 * （与 PLAN §4.26 的过期例外同一条道理），否则例外表只会越堆越大。
 */
function staleRoleExceptions(sources: readonly Source[]): string[] {
  return HAND_ROLE_EXCEPTIONS.filter((file) => {
    const source = sources.find((entry) => entry.file === file);
    // 用 `String.prototype.match` 而不是 `RegExp.prototype.test`：`HAND_ROLES` 带 `g` 标志，`test()` 从
    // 上次的 `lastIndex` 继续并改写它，结果会随调用顺序变（2026-12-07 复核 N1）。
    return source === undefined || code(source.text).match(HAND_ROLES) === null;
  });
}

/**
 * 自己画 `<svg>` 的文件（PLAN §4.14 / AGENTS.md：图标一律用 `lucide-react`，以后不再手画字形）。窗口按钮、
 * `PinGlyph`、`FullscreenGlyph` 是用户批准保留的手画项，`CrewLogo` 是项目自己的 logo（用户 2026-12-09）；`FlowCanvas` 里的两个 swatch 是图例的连线样式
 * 示意，不是图标，也一并登记。名单只许删不许加：加一条要先改 PLAN §4.14 与 AGENTS.md 并取得 Commander
 * 同意。文件里已经不再出现 `<svg>` 时测试会报，提醒两边一起删（与 `staleRoleExceptions` 同理）。
 */
const HAND_SVG_EXCEPTIONS: readonly string[] = [
  "shell/Topbar.tsx", // 窗口按钮（最小化 / 最大化 / 还原 / 关闭）
  "workspace/view/PinGlyph.tsx", // 标签上的图钉
  "flow/view/FullscreenGlyph.tsx", // 全屏 / 退出全屏
  "flow/view/FlowCanvas.tsx", // 图例的连线样式 swatch，不是字形
  "widgets/agentIcon.tsx", // pi / claude / codex 的品牌图标（用户 2026-12-08），lucide 没有品牌标志
  "widgets/CrewLogo.tsx", // crew 自己的 logo（用户 2026-12-09 定为项目 logo），源文件 desktop/icons/crew-logo.svg
];

/** 不带 `g`：`test()` 才不会留下 `lastIndex`（同 `HAND_ROLES` 的复核 N1）。 */
const HAND_SVG = /<svg\b/u;

/** 哪些文件自己画了 `<svg>`（`file: <svg>`，一条一行）。 */
function handSvgs(sources: readonly Source[]): string[] {
  const found: string[] = [];
  for (const source of sources) {
    if (HAND_SVG_EXCEPTIONS.includes(source.file)) continue;
    if (HAND_SVG.test(code(source.text))) {
      found.push(`${source.file}: <svg> (use a lucide icon; register an exception in PLAN §4.14 / AGENTS.md)`);
    }
  }
  return found;
}

/** 登记的例外文件里还有没有 `<svg>`；没有的要两边一起删，名单只能缩。 */
function staleSvgExceptions(sources: readonly Source[]): string[] {
  return HAND_SVG_EXCEPTIONS.filter((file) => {
    const source = sources.find((entry) => entry.file === file);
    return source === undefined || !HAND_SVG.test(code(source.text));
  });
}

/**
 * 原生 `title` 提示与绕过统一组件的写法（规则 8）。每条一个 `g` 正则，只用 `matchAll`（不碰 `lastIndex`）。
 * DOM 元素上的 JSX `title=` 不靠正则：属性值里的 `>`（比较、泛型、JSX 值）会让正则提前断开标签，见
 * `domTitleAttr`（评审 P1-2）。造 DOM 的属性对象（CodeMirror 的 mark / widget、`createElement`）：
 * `editor/`、`term/` 下任何 `title` 键都算（简写、带引号、嵌套都认；这两处现在一个也没有）；别处认
 * `createElement(…)` 语句里的、`attributes: {…}` 里的、和 `class:` 同在一个对象里的 `title` 键。
 * 不在检查范围内的写法：`el.title = …`（和数据对象的 `patch.title = …` 分不开）、
 * `Object.assign(el, { title })`、`setAttribute(变量, …)`。
 */
/** 对象里的 `title` 键：`title:`、简写 `{ title }` / `{ a, title, b }`、带引号的 `"title":`。 */
const TITLE_KEY = String.raw`(?:\btitle\s*[:,}]|["'\x60]title["'\x60]\s*:)`;
const NATIVE_TITLES: readonly { pattern: RegExp; what: string; only?: (file: string) => boolean }[] = [
  { pattern: /\bsetAttribute\(\s*["'`]title["'`]/gu, what: 'setAttribute("title", …)' },
  { pattern: new RegExp(String.raw`\bcreateElement\(\s*["'\x60][a-z][\w-]*["'\x60]\s*,[^;]*?${TITLE_KEY}`, "gu"), what: "a DOM element built with a title attribute" },
  { pattern: new RegExp(String.raw`\battributes\s*:\s*\{[^;]*?${TITLE_KEY}`, "gu"), what: "a title in an attribute object" },
  { pattern: new RegExp(String.raw`\{[^{};]*\bclass\s*:[^{};]*${TITLE_KEY}`, "gu"), what: "a title in an attribute object" },
  { pattern: new RegExp(String.raw`\{[^{};]*${TITLE_KEY}[^{};]*\bclass\s*:`, "gu"), what: "a title in an attribute object" },
  {
    pattern: new RegExp(TITLE_KEY, "gu"),
    what: "a title key in editor/ or term/ (those build DOM by hand; use data-hint or pointerHints)",
    only: (file) => file.startsWith("editor/") || file.startsWith("term/"),
  },
  { pattern: /\bfrom\s+["']@radix-ui\/react-tooltip["']/gu, what: "@radix-ui/react-tooltip outside widgets/Tooltip.tsx" },
  { pattern: /data-hint/gu, what: "data-hint outside editor/ (React code wraps the element in <Hint>)" },
];

/**
 * 有没有小写 JSX 标签（DOM 元素）带 `title=` 属性。从 `<` + 小写标签名起往后扫：记 `{}` 深度和引号，
 * 深度 0 时遇到 `>` 才是标签结束，深度 0 时遇到「空白 + `title` + `=`」就是违规。标签名前面必须不是
 * 标识符字符（`Array<string>`、`useState<T>` 不是标签），后面必须是空白、`/` 或 `>`（`i<n;` 不是标签）。
 */
function domTitleAttr(text: string): boolean {
  for (const start of text.matchAll(/(?<![\w$.)\]])<([a-z][\w-]*)(?=[\s/>])/gu)) {
    let i = (start.index ?? 0) + start[0].length;
    let depth = 0;
    let quote: string | null = null;
    for (; i < text.length; i++) {
      const c = text[i];
      if (quote !== null) {
        if (c === "\\") i++;
        else if (c === quote) quote = null;
        continue;
      }
      if (c === '"' || c === "'" || c === "`") quote = c;
      else if (c === "{") depth++;
      else if (c === "}") {
        depth--;
        // 认错了起点（表达式里的 `a <b …`）：括号先合上了，不是标签。
        if (depth < 0) break;
      } else if (depth === 0 && c === ">") break;
      else if (depth === 0 && /\s/u.test(c ?? "") && /^\s+title\s*=(?!=)/u.test(text.slice(i, i + 40))) return true;
    }
  }
  return false;
}
/** 哪些文件可以碰规则 8 里的哪一条：统一组件自己用 Radix Tooltip、认 `data-hint`；CodeMirror 造的 DOM 用 `data-hint`。 */
function titleRuleApplies(file: string, what: string): boolean {
  if (file === "widgets/Tooltip.tsx") return !what.startsWith("@radix-ui/react-tooltip") && !what.startsWith("data-hint");
  if (file.startsWith("editor/")) return !what.startsWith("data-hint");
  return true;
}

/** 哪些文件写了原生提示或绕过了统一组件（`file: 写法`，同一文件同一写法只报一次）。 */
function nativeTitles(sources: readonly Source[]): string[] {
  const found: string[] = [];
  for (const source of sources) {
    const text = code(source.text);
    const hits = new Set<string>();
    if (domTitleAttr(text)) hits.add("title= on a DOM element");
    for (const { pattern, what, only } of NATIVE_TITLES) {
      if (only !== undefined && !only(source.file)) continue;
      if (!titleRuleApplies(source.file, what)) continue;
      if ([...text.matchAll(pattern)].length > 0) hits.add(what);
    }
    for (const what of hits) found.push(`${source.file}: ${what} (use Hint from web/src/widgets/Tooltip.tsx, PLAN §4.14)`);
  }
  return found;
}

/** `DropdownMenu.Root` 的模态默认值（`@radix-ui/react-dropdown-menu`）会在打开时注入 `<style>`：见 PLAN §2/§4.14。 */
const MODAL_MENU = /<(?:DropdownMenu|Menu)\.Root\b(?:=>|[^<>])*/gu;

/**
 * `@radix-ui/react-dropdown-menu` 唯一的 import 写法：`import * as DropdownMenu`。
 * 认死写法才能靠命名空间名找出所有 `<…Root>`（`import * as DropdownMenuPrimitive`、`import { Root }`
 * 两种常见写法都会让 `modalMenus()` 看不见根节点，2026-12-07 复核 N2）。`import type …` 不算：编译后不留下东西。
 */
const MENU_CLAUSE = /\bimport\s+(type\s+)?([^;]*?)\s*from\s*["']@radix-ui\/react-dropdown-menu["']/gu;
const MENU_NAMESPACE_CLAUSE = /^\*\s+as\s+DropdownMenu$/u;

/** 这个文件的 dropdown-menu import 是不是都写成了 `import * as DropdownMenu`（没有 import 时也算）。 */
function menuImportIsNamespace(text: string): boolean {
  for (const match of text.matchAll(MENU_CLAUSE)) {
    if (match[1] !== undefined) continue;
    if (MENU_NAMESPACE_CLAUSE.test((match[2] ?? "").trim())) continue;
    return false;
  }
  return true;
}

/** 非模态开关（`modal={false}` 或 `modal={false}` 的简写 `modal={!true}` 不算，只认字面 false）。 */
const MODAL_FALSE = /\bmodal\s*=\s*\{\s*false\s*\}/u;

/** 哪些 `<DropdownMenu.Root>` 没带 `modal={false}`（`file: <DropdownMenu.Root …>`，一条一行）。 */
function modalMenus(sources: readonly Source[]): string[] {
  const found: string[] = [];
  for (const source of sources) {
    const text = code(source.text);
    if (!text.includes("@radix-ui/react-dropdown-menu")) continue;
    if (!menuImportIsNamespace(text)) {
      found.push(`${source.file}: use import * as DropdownMenu from "@radix-ui/react-dropdown-menu" (PLAN §4.14)`);
      continue;
    }
    for (const match of text.matchAll(MODAL_MENU)) {
      if (!MODAL_FALSE.test(match[0])) {
        found.push(`${source.file}: ${match[0].trim()} (pass modal={false}, PLAN §4.14)`);
      }
    }
  }
  return found;
}

/**
 * 不引入的依赖（PLAN §2「明确不引入」）：成套带样式的组件库，以及 Radix 里会拉 `react-remove-scroll`
 * 的那几个包（它们往页面注入 `<style>`，严格 CSP 下会被拦；见 `~/.crew/reports/ui-lib-research.md` §五.2）。
 * 以 `/` 结尾的是 scope，按前缀比；其余按包名本身或它的子路径比。
 * `dropdown-menu` 不在名单里：它也经 `react-menu` 依赖 `react-remove-scroll`，但只许非模态用
 * （`modalMenus()` 盯着 `modal={false}`，PLAN §4.14）。
 */
const BANNED_DEPS: readonly string[] = [
  "@radix-ui/react-select",
  "@radix-ui/react-dialog",
  "@radix-ui/react-popover",
  "react-remove-scroll",
  "@mui/",
  "antd",
  "@mantine/",
  "@chakra-ui/",
  "@fluentui/",
];

interface PackageJson {
  dependencies?: Record<string, string>;
  devDependencies?: Record<string, string>;
}

/** `package.json` 里命中黑名单的包（直接依赖，含 devDependencies）。 */
function bannedDeps(pkg: PackageJson): string[] {
  const names = [...Object.keys(pkg.dependencies ?? {}), ...Object.keys(pkg.devDependencies ?? {})];
  return names.filter((name) =>
    BANNED_DEPS.some((banned) => (banned.endsWith("/") ? name.startsWith(banned) : name === banned || name.startsWith(`${banned}/`))),
  );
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

test("hand-written menu / tooltip / switch / tab roles fail except for the context menu", () => {
  const sources: Source[] = [
    { file: "widgets/ContextMenu.tsx", text: '<ul role="menu"><li role="none"><button role="menuitem" /></li></ul>' },
    { file: "pages/StaffPage.tsx", text: '<div role="tablist"><button role="tab" /></div>' },
    { file: "term/TermSettingsSection.tsx", text: '<button role="switch" aria-checked={on} />' },
    { file: "shell/Tip.tsx", text: '// role="tooltip" 写在注释里不算\nconst Tip = () => <div role="tooltip" />;' },
    { file: "shell/Quoted.tsx", text: "const a = <div role='menu' />; const b = <div role={`switch`} />;" },
    { file: "shell/Braced.tsx", text: 'const a = <div role={"tablist"} />;' },
    { file: "shell/Props.tsx", text: 'const el = createElement("div", { role: "menuitem" });' },
    { file: "shell/Selector.ts", text: "el.closest(\"button, [role='tab'], [role='menuitem']\");" },
    { file: "widgets/Tooltip.tsx", text: '<Tooltip.Content className="tooltip" />' },
  ];
  assert.deepEqual(handRoles(sources), [
    'pages/StaffPage.tsx: role="tablist" (use the Radix primitive in web/src/widgets, PLAN §4.14)',
    'pages/StaffPage.tsx: role="tab" (use the Radix primitive in web/src/widgets, PLAN §4.14)',
    'term/TermSettingsSection.tsx: role="switch" (use the Radix primitive in web/src/widgets, PLAN §4.14)',
    'shell/Tip.tsx: role="tooltip" (use the Radix primitive in web/src/widgets, PLAN §4.14)',
    'shell/Quoted.tsx: role="menu" (use the Radix primitive in web/src/widgets, PLAN §4.14)',
    'shell/Quoted.tsx: role="switch" (use the Radix primitive in web/src/widgets, PLAN §4.14)',
    'shell/Braced.tsx: role="tablist" (use the Radix primitive in web/src/widgets, PLAN §4.14)',
    'shell/Props.tsx: role="menuitem" (use the Radix primitive in web/src/widgets, PLAN §4.14)',
  ]);
});

test("a role exception the code no longer needs is reported, so the list can only shrink", () => {
  const kept: Source[] = [{ file: "widgets/ContextMenu.tsx", text: '<button role="menuitem" />' }];
  // 连调两次：带 `g` 的正则用 `.test()` 时会留下 `lastIndex`，第二次就会误报（复核 N1）。
  assert.deepEqual(staleRoleExceptions(kept), []);
  assert.deepEqual(staleRoleExceptions(kept), []);
  const gone: Source[] = [{ file: "widgets/ContextMenu.tsx", text: '<button />' }];
  assert.deepEqual(staleRoleExceptions(gone), ["widgets/ContextMenu.tsx"]);
  assert.deepEqual(staleRoleExceptions([]), ["widgets/ContextMenu.tsx"]);
});

test("a hand-drawn <svg> outside the registered files fails (PLAN §4.14)", () => {
  const sources: Source[] = [
    { file: "shell/Topbar.tsx", text: 'const a = <svg viewBox="0 0 10 10" />;' },
    { file: "shell/NewIcon.tsx", text: 'const a = <svg viewBox="0 0 10 10" />;' },
    { file: "shell/Comment.tsx", text: '// <svg> 写在注释里不算\nconst a = 1;' },
  ];
  assert.deepEqual(handSvgs(sources), [
    "shell/NewIcon.tsx: <svg> (use a lucide icon; register an exception in PLAN §4.14 / AGENTS.md)",
  ]);
});

test("an <svg> exception the file no longer needs is reported, so the list can only shrink", () => {
  const all = HAND_SVG_EXCEPTIONS.map((file) => ({ file, text: '<svg viewBox="0 0 1 1" />' }));
  assert.deepEqual(staleSvgExceptions(all), []);
  const gone = all.map((source) => (source.file === "shell/Topbar.tsx" ? { file: source.file, text: "<div />" } : source));
  assert.deepEqual(staleSvgExceptions(gone), ["shell/Topbar.tsx"]);
  assert.deepEqual(staleSvgExceptions([]), [...HAND_SVG_EXCEPTIONS]);
});

test("a DropdownMenu root must be non-modal, because the modal one injects <style>", () => {
  const head = 'import * as DropdownMenu from "@radix-ui/react-dropdown-menu";';
  const sources: Source[] = [
    { file: "shell/Good.tsx", text: `${head}\nconst a = <DropdownMenu.Root modal={false}><DropdownMenu.Trigger /></DropdownMenu.Root>;` },
    { file: "shell/Bad.tsx", text: `${head}\nconst a = <DropdownMenu.Root><DropdownMenu.Trigger /></DropdownMenu.Root>;` },
    { file: "shell/Alias.tsx", text: `${head}\nconst a = <Menu.Root modal={false} />;` },
    { file: "shell/Other.tsx", text: 'const a = <DropdownMenu.Root />;' },
    {
      file: "shell/Arrow.tsx",
      text: `${head}\nconst a = <DropdownMenu.Root onOpenChange={(o) => set(o)} modal={false}><DropdownMenu.Trigger /></DropdownMenu.Root>;`,
    },
  ];
  assert.deepEqual(modalMenus(sources), ["shell/Bad.tsx: <DropdownMenu.Root (pass modal={false}, PLAN §4.14)"]);
});

test("a dropdown menu is imported as import * as DropdownMenu, so every root is visible", () => {
  const namespace = 'import * as DropdownMenu from "@radix-ui/react-dropdown-menu";';
  const sources: Source[] = [
    { file: "shell/Good.tsx", text: `${namespace}\nconst a = <DropdownMenu.Root modal={false} />;` },
    { file: "shell/Primitive.tsx", text: 'import * as DropdownMenuPrimitive from "@radix-ui/react-dropdown-menu";\nconst a = <DropdownMenuPrimitive.Root />;' },
    { file: "shell/Named.tsx", text: 'import { Root, Trigger } from "@radix-ui/react-dropdown-menu";\nconst a = <Root />;' },
    { file: "shell/Mixed.tsx", text: `${namespace}\nimport { Portal } from "@radix-ui/react-dropdown-menu";\nconst a = <DropdownMenu.Root modal={false} />;` },
  ];
  assert.deepEqual(modalMenus(sources), [
    'shell/Primitive.tsx: use import * as DropdownMenu from "@radix-ui/react-dropdown-menu" (PLAN §4.14)',
    'shell/Named.tsx: use import * as DropdownMenu from "@radix-ui/react-dropdown-menu" (PLAN §4.14)',
    'shell/Mixed.tsx: use import * as DropdownMenu from "@radix-ui/react-dropdown-menu" (PLAN §4.14)',
  ]);
});

test("native title hints and bypasses of the Hint component are reported; component title props and svg <title> are not", () => {
  const hint = (file: string, text: string): string[] => nativeTitles([{ file, text }]);
  const says = (file: string, ...whats: string[]) => whats.map((what) => `${file}: ${what} (use Hint from web/src/widgets/Tooltip.tsx, PLAN §4.14)`);
  const DOM = "title= on a DOM element";
  const OBJ = "a title in an attribute object";
  const DIR = "a title key in editor/ or term/ (those build DOM by hand; use data-hint or pointerHints)";
  assert.deepEqual(hint("shell/A.tsx", '<div className="x" title="a hint" />'), says("shell/A.tsx", DOM));
  // 多行属性、前面的属性值里有箭头函数，都不影响。
  assert.deepEqual(hint("shell/B.tsx", '<button\n  onClick={() => go()}\n  title={t("Go")}\n>x</button>'), says("shell/B.tsx", DOM));
  // 评审 P1-2 的 A、B、C：前面属性值里的比较运算符、TS 泛型、JSX 值都不会让标签提前结束。
  assert.deepEqual(hint("shell/PA.tsx", '<div className={n > 1 ? "a" : "b"} title="x" />'), says("shell/PA.tsx", DOM));
  assert.deepEqual(
    hint("shell/PB.tsx", "<div onClick={(e: MouseEvent<HTMLDivElement>) => go(e)} title=\"x\" />"),
    says("shell/PB.tsx", DOM),
  );
  assert.deepEqual(hint("shell/PC.tsx", '<div icon={<Icon />} title="x" />'), says("shell/PC.tsx", DOM));
  assert.deepEqual(hint("term/session/S.ts", 'host.setAttribute("title", look.linkTitle);'), says("term/session/S.ts", 'setAttribute("title", …)'));
  // D、E、F：editor/ 下任何写法的 title 键都算（简写、带引号、前面先有嵌套对象）。
  assert.deepEqual(hint("editor/PD.ts", 'const a = el("a", { title }, label);'), says("editor/PD.ts", DIR));
  assert.deepEqual(hint("editor/PE.ts", 'const a = el("a", { "title": tr("Open") });'), says("editor/PE.ts", DIR));
  assert.deepEqual(hint("editor/PF.ts", 'const a = el("a", { style: { color: "red" }, title: tr("Open") });'), says("editor/PF.ts", DIR));
  // G：CodeMirror 自己的 attributes 写法，放在哪个目录都算。
  assert.deepEqual(hint("widgets/PG.ts", 'Decoration.mark({ attributes: { title: "x" } });'), says("widgets/PG.ts", OBJ));
  // H：class 不在第一个键也算。
  assert.deepEqual(hint("widgets/PH.ts", 'mark(a, b, { "data-x": "1", class: "a", title: "x" });'), says("widgets/PH.ts", OBJ));
  assert.deepEqual(hint("widgets/PH2.ts", 'mark(a, b, { title: "x", class: "a" });'), says("widgets/PH2.ts", OBJ));
  assert.deepEqual(
    hint("shell/PCE.ts", 'const n = document.createElement("span", { is: "x" }); const m = createElement("a", { "title": t("x") });'),
    says("shell/PCE.ts", "a DOM element built with a title attribute"),
  );
  assert.deepEqual(
    hint("shell/C.tsx", 'import * as Tooltip from "@radix-ui/react-tooltip";'),
    says("shell/C.tsx", "@radix-ui/react-tooltip outside widgets/Tooltip.tsx"),
  );
  assert.deepEqual(
    hint("shell/D.tsx", '<span data-hint={t("Saved")} />'),
    says("shell/D.tsx", "data-hint outside editor/ (React code wraps the element in <Hint>)"),
  );
  assert.deepEqual(hint("desktop/ui/src/App.tsx", '<p title="x">y</p>'), says("desktop/ui/src/App.tsx", DOM));

  // 不算的：组件的 `title` prop、SVG 的 `<title>` 元素、注释、数据对象、泛型与比较、统一组件自己、CodeMirror 的 data-hint。
  assert.deepEqual(hint("shell/E.tsx", '<Modal title={t("Undo failed")} onClose={close}>x</Modal>'), []);
  assert.deepEqual(hint("shell/F.tsx", '<PaneTitleBar title={title} focused={focused} />'), []);
  assert.deepEqual(hint("shell/G.tsx", '<svg role="img"><title>{label}</title><path d="M0 0" /></svg>'), []);
  assert.deepEqual(hint("shell/H.tsx", "// 以前这里是 title={label}\nconst x = 1;"), []);
  assert.deepEqual(hint("pages/I.ts", 'const body = { title: title.trim(), text };\nconfirm({ title: t("Retire") });'), []);
  assert.deepEqual(hint("pages/J.tsx", 'const r = useRef<HTMLElement>(null);\nif (i<n) x = { title: 1 };\nconst k = a < b && c; const o = { title };'), []);
  assert.deepEqual(hint("widgets/Tooltip.tsx", 'import * as Tooltip from "@radix-ui/react-tooltip";\nclosest("[data-hint]");'), []);
  assert.deepEqual(hint("editor/K.ts", 'el("a", { class: "wikilink", "data-hint": tr("Open") });'), []);
});

test("component libraries and the Radix packages that inject <style> are not dependencies", () => {
  assert.deepEqual(
    bannedDeps({
      dependencies: { react: "^19", "@radix-ui/react-tooltip": "1.4.3", antd: "^5", "@mui/material": "^6" },
      devDependencies: { "react-remove-scroll": "^2", "@radix-ui/react-popover": "1.1.15" },
    }),
    ["antd", "@mui/material", "react-remove-scroll", "@radix-ui/react-popover"],
  );
  assert.deepEqual(bannedDeps({ dependencies: { "@radix-ui/react-tabs": "1.2.3", "lucide-react": "1.88.0" } }), []);
});

test("an import that does not resolve is reported instead of skipped", () => {
  assert.deepEqual(check([src("pages/a.ts", "./missing")], {}).violations, ["pages/a.ts -> pages/missing: cannot resolve the import"]);
});

// ---- keys/ 不按字面比较键名（PLAN §4.39.9） ----

/** `keys/` 里允许按字面比较的键名：Esc / Tab / Enter（固定行）、修饰键自己、输入法的 `Process`。 */
const KEY_LITERALS_ALLOWED: ReadonlySet<string> = new Set([
  "Escape",
  "Tab",
  "Enter",
  "Process",
  ...["Control", "Meta", "Shift", "Alt", "AltGraph", "OS"],
  ...["Control", "Shift", "Alt", "Meta", "OS"].flatMap((name) => [`${name}Left`, `${name}Right`]),
]);

/** `key` / `code` 与字符串字面量比较（两个方向、中间可以有 `.toLowerCase()` 这类调用）。 */
const KEY_COMPARE = [
  /\b(?:key|code)\b(?:\.\w+\(\s*\))*\s*[!=]==?\s*(["'`])([^"'`]*)\1/gu,
  /(["'`])([^"'`]*)\1\s*[!=]==?\s*[\w.]*\b(?:key|code)\b(?!\s*\()/gu,
];

/** 绕开等号的写法：拿正则或字符串方法去认 `key` / `code`、对它们 `switch`、拿它们查集合或表（修饰键的认法在 `keymap/chord.ts` 的 `isModifierOnly`）。 */
const KEY_MATCH = [
  /\.has\(\s*[\w.]*\b(?:key|code)\s*\)/u,
  /\[\s*[\w.]*\b(?:key|code)\s*\]/u,
  /\.(?:exec|test|match)\(\s*[\w.]*\b(?:key|code)\s*\)/u,
  /\b(?:key|code)\b(?:\.\w+\(\s*\))*\.(?:startsWith|endsWith|includes|match|test)\(/u,
  /\bswitch\s*\(\s*[\w.]*\b(?:key|code)\b/u,
];

/** `keys/` 下非测试文件里按字面比较键名的地方：新命令要进 `keymap/commands.ts` 的命令表。 */
function keyLiterals(sources: readonly Source[]): string[] {
  const problems: string[] = [];
  for (const source of sources) {
    if (moduleOf(source.file) !== "keys") continue;
    const body = code(source.text);
    for (const pattern of KEY_COMPARE) {
      for (const match of body.matchAll(pattern)) {
        const literal = match[2] ?? "";
        if (!KEY_LITERALS_ALLOWED.has(literal)) problems.push(`${source.file}: compares a key name literally (${JSON.stringify(literal)})`);
      }
    }
    for (const pattern of KEY_MATCH) {
      if (pattern.test(body)) problems.push(`${source.file}: matches key / code without the command table (${pattern.source})`);
    }
  }
  return problems;
}

test("keys/ compares no key names literally outside the command table", () => {
  // 真代码：`keys/` 下所有非测试文件（含 `browser.ts`）。
  assert.deepEqual(keyLiterals(readSources()), []);
  // 造出来的源码先证明这条能失败：两个方向的比较、`toLowerCase()`、正则、`startsWith`、`switch`。
  const probes: Source[] = [
    { file: "keys/a.ts", text: 'if (event.code === "KeyT") run();' },
    { file: "keys/b.ts", text: 'if (event.key.toLowerCase() === "t") run();' },
    { file: "keys/c.ts", text: 'if ("F5" === event.key) run();' },
    { file: "keys/d.ts", text: "const index = /^Digit([1-8])$/.exec(event.code);" },
    { file: "keys/e.ts", text: 'if (event.code.startsWith("Numpad")) return null;' },
    { file: "keys/f.ts", text: 'switch (event.key) { case "ArrowLeft": return "left"; }' },
    { file: "keys/g.ts", text: "if (event.key !== 'w') return;" },
    { file: "keys/k.ts", text: 'const KEYS = new Set(["t"]);\nif (KEYS.has(event.key)) run();' },
    { file: "keys/l.ts", text: "const command = TABLE[event.code];" },
  ];
  assert.equal(keyLiterals(probes).length, 9, keyLiterals(probes).join("\n"));
  // 允许的：Esc / Enter / 修饰键 / Process，注释里写的，别的目录。
  const fine: Source[] = [
    { file: "keys/h.ts", text: 'if (event.key === "Escape" || event.code === "Escape") cancel();\nif (event.key === "Enter") go();' },
    { file: "keys/i.ts", text: '// event.key === "t" was the old way\nconst m = event.key === "Process";' },
    { file: "shell/j.ts", text: 'if (event.key === "ArrowUp") move(-1);' },
  ];
  assert.deepEqual(keyLiterals(fine), []);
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

/** `desktop/ui/src` 的界面代码（选择页），文件名带上 `desktop/ui/src/` 前缀，免得和 `web/src` 的同名文件混在一起。 */
function readDesktopSources(): Source[] {
  const root = fileURLToPath(new URL("../../desktop/ui/src/", import.meta.url));
  const out: Source[] = [];
  const walk = (dir: string) => {
    for (const entry of readdirSync(posix.join(root, dir), { withFileTypes: true })) {
      const rel = dir === "" ? entry.name : `${dir}/${entry.name}`;
      if (entry.isDirectory()) walk(rel);
      else if (/\.tsx?$/u.test(entry.name) && !/\.test\.ts$/u.test(entry.name) && !entry.name.endsWith(".d.ts")) {
        out.push({ file: `desktop/ui/src/${rel}`, text: readFileSync(posix.join(root, rel), "utf8") });
      }
    }
  };
  walk("");
  return out;
}

/** `app.css` 去掉注释：注释里可以提 `.faint.over`、`text-overflow: ellipsis`，规则本身不行。 */
function readCss(): string {
  const css = readFileSync(fileURLToPath(new URL("./app.css", import.meta.url)), "utf8");
  return css.replace(/\/\*[\s\S]*?\*\//gu, "");
}

/** 一条 CSS 规则：选择器组 + 声明块（规则之间不嵌套，按 `}` 切开就够）。 */
function cssRules(css: string): { selectors: string[]; body: string }[] {
  const out: { selectors: string[]; body: string }[] = [];
  for (const match of css.matchAll(/([^{}]+)\{([^{}]*)\}/gu)) {
    const selectors = (match[1] ?? "").split(",").map((s) => s.trim().replace(/\s+/gu, " ")).filter(Boolean);
    out.push({ selectors, body: match[2] ?? "" });
  }
  return out;
}

/** 在岗树里仍在省略的元素（用户 2026-12-09：「…」省略依旧存在，要求不要省略文字）。
 *  在岗树 = `#instances` 里的实例行、组头与名字按钮：`.row.inst`、`.row.grp`、`.inst-open`。
 *  Shell 行（`.row.inst.shell`）与员工档案行不在这条规则里（#397 的范围），仍是省略号。 */
const INSTANCE_SELECTOR = /^\.(row\.inst|row\.grp|inst-open)\b/u;

/** Shell 行也带 `.row.inst`（`"row inst shell"`），但它在「Shell」组里，不归在岗树管。 */
function inInstanceTree(selector: string): boolean {
  return INSTANCE_SELECTOR.test(selector) && !/\.shell\b/u.test(selector);
}

/** 规则是不是比在岗树的选择器更具体：在岗树里的元素也命中 `.row .name`（`0,0,2,0`）、
 *  `.row > .name`（`0,0,2,0`）这类共用规则，它写的 `ellipsis` 得靠一条更具体的 `clip` 盖回去。
 *  这里只比「最具体的那个复合选择器」的 id / 类 / 类型计数，不是完整层叠算法：够用，而且只要
 *  反例能证明这条检查会失败。 */
function specificity(selector: string): [number, number, number] {
  const ids = (selector.match(/#[\w-]+/gu) ?? []).length;
  const classes = (selector.match(/\.[\w-]+|\[[^\]]*\]|:(?!:)[\w-]+/gu) ?? []).length;
  const types = (selector.match(/(?:^|[\s>+~])([a-z][\w-]*)/gu) ?? []).length;
  return [ids, classes, types];
}

function moreSpecific(a: string, b: string): boolean {
  const [ai, ac, at] = specificity(a);
  const [bi, bc, bt] = specificity(b);
  if (ai !== bi) return ai > bi;
  if (ac !== bc) return ac > bc;
  return at > bt;
}

function instanceEllipsis(css: string): string[] {
  const problems: string[] = [];
  const rules = cssRules(css);
  for (const rule of rules) {
    if (!/text-overflow:\s*ellipsis/u.test(rule.body)) continue;
    const hits = rule.selectors.filter(inInstanceTree);
    if (hits.length > 0) problems.push(`${hits.join(", ")} still says text-overflow: ellipsis`);
  }
  // 共用规则（`.row .name`）上的 ellipsis 是给 Shell 行与员工档案行的，在岗树靠一条更具体的 `clip`
  // 盖回去；删掉那条 `clip`，在岗行就又会出现「…」。只算落在名字元素上的共用规则（`.row .name`）：
  // `.row .r` 这类在在岗树里没人用，Shell 行与员工档案行照旧省略。
  const names = (selector: string) => selector.split(/[\s>+~]+/u).pop()?.includes(".name") ?? false;
  const shared = rules
    .filter((rule) => /text-overflow:\s*ellipsis/u.test(rule.body))
    .flatMap((rule) => rule.selectors)
    .filter((selector) => !inInstanceTree(selector) && /^\.row\b/u.test(selector) && names(selector));
  const clips = rules
    .filter((rule) => /text-overflow:\s*clip/u.test(rule.body))
    .flatMap((rule) => rule.selectors)
    .filter(inInstanceTree);
  // 实例行与组头是两种行，各有自己的名字元素：`clip` 只盖住其中一种，另一种就又会出现「…」。
  // 所以每种都要求一条对应的、更具体的 `clip`，而不是「有任意一条就算过」。
  const scopes = [".row.inst", ".row.grp"];
  for (const selector of shared) {
    const cover = (scope: string) =>
      clips.some((clip) => clip.startsWith(scope) && names(clip) && moreSpecific(clip, selector));
    if (!scopes.every(cover)) {
      const missing = scopes.filter((scope) => !cover(scope)).join(", ");
      problems.push(
        `${selector} still says text-overflow: ellipsis and ${missing} has no more specific clip rule, so those in-duty names would show …`,
      );
    }
  }
  return problems;
}

/** 标签的选中态不许过渡（用户 2026-12-10「切换 tab 时旧 tab 闪一下」）：选中态的底色、文字、描边、反向圆角
 *  要和内容区同一帧换。只有未选中标签的悬停底（`.sheet-tab::before` 的 background-color）可以淡入淡出；
 *  它和选中描边共用 `::before`，所以 `.sheet-tab.on::before` 要 `transition: none`（变成选中时立刻去掉悬停底），
 *  底色还要和 `::before` 静止时相同（失去选中时没有可过渡的差值，不会先闪出一块悬停底再淡掉）。 */
function tabSelectionTransitions(css: string): string[] {
  const problems: string[] = [];
  const rules = cssRules(css);
  const onTab = (selector: string) => /\.sheet-tab(?![\w-])/u.test(selector) || /\.sheet-tab-/u.test(selector);
  const decl = (body: string, prop: string) =>
    new RegExp(`(?:^|;)\\s*${prop}\\s*:\\s*([^;]+)`, "u").exec(body)?.[1]?.trim() ?? null;
  // 过渡的属性：简写取每段的第一个词，`transition-property` 直接是列表；`none` 不算。
  const transitioned = (body: string): string[] => {
    const short = decl(body, "transition");
    const long = decl(body, "transition-property");
    const props = [
      ...(short === null ? [] : short.split(",").map((part) => part.trim().split(/\s+/u)[0] ?? "")),
      ...(long === null ? [] : long.split(",").map((part) => part.trim())),
    ];
    return props.filter((prop) => prop !== "" && prop !== "none");
  };
  for (const rule of rules) {
    const selectors = rule.selectors.filter(onTab);
    if (selectors.length === 0) continue;
    const props = transitioned(rule.body);
    const animation = [decl(rule.body, "animation"), decl(rule.body, "animation-name")].find((v) => v !== null && v !== "none");
    for (const selector of selectors) {
      if (props.length > 0 && (selector !== ".sheet-tab::before" || props.some((prop) => prop !== "background-color"))) {
        problems.push(`${selector} transitions ${props.join(", ")}: only .sheet-tab::before may transition, and only background-color`);
      }
      if (animation !== undefined) {
        problems.push(`${selector} runs animation ${animation}: tab selection changes in one frame; move position motion to workspace/view/tabMotion.ts`);
      }
    }
  }
  const before = rules.filter((rule) => rule.selectors.includes(".sheet-tab::before"));
  const onRules = rules.filter((rule) => rule.selectors.includes(".sheet-tab.on::before"));
  for (const [name, list] of [[".sheet-tab::before", before], [".sheet-tab.on::before", onRules]] as const) {
    if (list.some((rule) => decl(rule.body, "background") !== null)) {
      problems.push(`${name} uses the background shorthand; write background-color so the selected and resting ::before can be compared`);
    }
  }
  if (!onRules.some((rule) => decl(rule.body, "transition") === "none" || decl(rule.body, "transition-property") === "none")) {
    problems.push(".sheet-tab.on::before does not say transition: none, so a hovered tab fades its hover background out after it is selected");
  }
  const resting = before.map((rule) => decl(rule.body, "background-color")).find((v) => v !== null) ?? null;
  const onBg = onRules.map((rule) => decl(rule.body, "background-color")).find((v) => v !== null) ?? resting;
  if (onBg !== resting) {
    problems.push(`.sheet-tab.on::before background-color (${onBg ?? "unset"}) differs from the resting .sheet-tab::before (${resting ?? "unset"}); make them equal so the old tab has nothing to fade when it loses selection`);
  }
  return problems;
}

/** 淡出标记的类名（`shell/Instances.tsx` 的 `FadeLine` 挂的 `faded`）：它不能出现在任何染色的规则里。
 *  `.faint.over` 会把整行染成 `--b` 橙色，`FadeLine` 曾借用 `over`（用户 2026-12-09 在真 app 里看到）。
 *  只读 `FadeLine` 所在的那个文件：类名从源码现读，不写死，改名后检查跟着新名字走。 */
function fadeMarkerClass(sources: Source[]): string | null {
  for (const source of sources) {
    if (!source.file.endsWith("shell/Instances.tsx")) continue;
    for (const match of source.text.matchAll(/className=\{\[[^\]]*\?\s*"([\w-]+)"\s*:/gu)) return match[1] ?? null;
  }
  return null;
}

function fadeMarkerIsColored(css: string, marker: string): string[] {
  const problems: string[] = [];
  for (const rule of cssRules(css)) {
    if (!/(^|;)\s*color\s*:/u.test(rule.body)) continue;
    const hits = rule.selectors.filter((selector) => selector.includes(`.${marker}`));
    if (hits.length > 0) problems.push(`${hits.join(", ")} paints .${marker}, so a faded line changes color`);
  }
  return problems;
}

/** `FadeLine` 用了 `over` 这个标记类：它已经归 `.count.over, .faint.over`（染 `--b`）。 */
function fadeUsesOverClass(sources: Source[]): string[] {
  const problems: string[] = [];
  for (const source of sources) {
    for (const line of source.text.split("\n")) {
      // `["fade", className, x ? "over" : ""]`、`"fade" + (x ? " over" : "")` 都算。
      if (/"\s*over\s*"/u.test(line) && /fade/iu.test(line)) problems.push(`${source.file}: fade marks the line with "over"`);
    }
  }
  return problems;
}

test("web/src follows the dependency directions of PLAN §4.26", () => {
  // 一次列出全部问题：violations = 方向违规（含转手），cycles = 目录成环（拆开环；例外只能删），
  // entryPoints = 按键监听 / 终端连接 / 动态 import 放错了地方，stale = 代码里已经没有的例外（两边一起删）。
  assert.deepEqual(check(readSources(), EXCEPTIONS), { violations: [], cycles: [], stale: [], entryPoints: [] });
});

test("web/src writes no menu / tooltip / switch / tab roles of its own (PLAN §4.14)", () => {
  assert.deepEqual(handRoles(readSources()), []);
});

test("the context-menu role exception is still needed (PLAN §4.14: the list may shrink, not grow)", () => {
  assert.deepEqual(staleRoleExceptions(readSources()), []);
});

test("web/src draws no <svg> of its own outside the registered files (PLAN §4.14)", () => {
  assert.deepEqual(handSvgs(readSources()), []);
});

test("the registered <svg> exceptions are still needed (PLAN §4.14 / AGENTS.md: the list may shrink, not grow)", () => {
  assert.deepEqual(staleSvgExceptions(readSources()), []);
});

test("web/src and desktop/ui/src show hover hints only through the Hint component, never a native title (PLAN §4.14)", () => {
  assert.deepEqual(nativeTitles([...readSources(), ...readDesktopSources()]), []);
});

test("every DropdownMenu root in web/src is non-modal (PLAN §4.14)", () => {
  assert.deepEqual(modalMenus(readSources()), []);
});

test("package.json has no component library and no style-injecting Radix package (PLAN §2)", () => {
  const pkg = JSON.parse(readFileSync(fileURLToPath(new URL("../../package.json", import.meta.url)), "utf8")) as PackageJson;
  assert.deepEqual(bannedDeps(pkg), []);
});

test("EXCEPTIONS matches the exception list in PLAN §4.26 (adding one means changing PLAN first)", () => {
  const plan = readFileSync(fileURLToPath(new URL("../../docs/PLAN.md", import.meta.url)), "utf8");
  assert.deepEqual(planExceptions(plan)?.sort(), Object.keys(EXCEPTIONS).sort());
});

/** 状态的颜色只许落在胶囊和连线里，不许落在 agent 标志框上（用户 2026-12-10：「只有工作中的 agent 才要给
 *  agent logo 标记颜色…因员工工作而等待或者已完成的 agent 不要给 agent logo 标记颜色」）。工作中例外：它天然
 *  该被看见。另外等待中的卡片不许整圈变蓝（「不要用蓝色包围整个 card」）：`.node.lit` 的描边 / 阴影要排除它，
 *  卡片级的 `[data-status="waiting"]` 也不许用工作色——`lit` 类还留着（连线和拖拽句柄靠它）。 */
const STATUS_COLOR = /var\(--(?:w|b|d|flow-lit|flow-warn)\b/u;

/** 去掉所有 `@media` 块，只留顶层规则：`cssRules` 按 `}` 切，媒体查询里外的同名选择器分不开。 */
function withoutMedia(css: string): string {
  let out = "";
  let from = 0;
  for (;;) {
    const at = css.indexOf("@media", from);
    if (at < 0) return out + css.slice(from);
    out += css.slice(from, at);
    const open = css.indexOf("{", at);
    if (open < 0) return out + css.slice(at);
    let depth = 0;
    let end = open;
    for (; end < css.length; end += 1) {
      if (css[end] === "{") depth += 1;
      else if (css[end] === "}") {
        depth -= 1;
        if (depth === 0) break;
      }
    }
    from = end + 1;
  }
}

/** 媒体查询 `query` 的每一块内容（括号配对，块里还可以有别的块）。 */
function mediaBlocks(css: string, query: string): string[] {
  const out: string[] = [];
  let from = 0;
  for (;;) {
    const at = css.indexOf(`@media ${query}`, from);
    if (at < 0) return out;
    const open = css.indexOf("{", at);
    if (open < 0) return out;
    let depth = 0;
    let end = open;
    for (; end < css.length; end += 1) {
      if (css[end] === "{") depth += 1;
      else if (css[end] === "}") {
        depth -= 1;
        if (depth === 0) break;
      }
    }
    out.push(css.slice(open + 1, end));
    from = end + 1;
  }
}

/** 光环（`.st-working::after`）不许被拿掉，只能停成静止的一圈：等待中是静止的蓝点、工作中是「点 + 环」
 *  （用户 2026-12-10），光环一旦 `display: none`，两处不动的地方（图例、胶囊）就一模一样了。
 *  必须静止的三处逐条点名：按选择器后缀猜（「不是以 `.st-working::after` 结尾就放过」）会把
 *  `.flow-legend .st-working::after` 这种后代选择器整条放过去，删掉它的 `animation: none` 也看不出来。 */
const STATIC_RINGS: { where: string; media: string | null }[] = [
  { where: ".flow-legend .st-working::after", media: null },
  { where: ".node .state .st-working::after", media: null },
  { where: ".st-working::after", media: "(prefers-reduced-motion: reduce)" },
];

function workingRing(css: string): string[] {
  const problems: string[] = [];
  const top = cssRules(withoutMedia(css));
  const base = top.filter((rule) => rule.selectors.includes(".st-working::after"));
  if (base.length === 0) problems.push(".st-working::after is gone, so working and waiting draw the same dot");
  if (!base.some((rule) => /animation\s*:\s*st-working-pulse/u.test(rule.body))) {
    problems.push(".st-working::after no longer runs st-working-pulse, so nothing marks working as alive");
  }
  for (const { where, media } of STATIC_RINGS) {
    const place = media === null ? where : `${where} inside @media ${media}`;
    const scoped = media === null ? withoutMedia(css) : mediaBlocks(css, media).join("\n");
    const rules = cssRules(scoped).filter((rule) => rule.selectors.includes(where));
    if (rules.length === 0) {
      problems.push(`${place} is missing, so the ring pulses where it must be static`);
      continue;
    }
    if (rules.some((rule) => /display\s*:\s*none/u.test(rule.body))) {
      problems.push(`${place} hides the working ring instead of stopping it`);
    }
    if (!rules.some((rule) => /animation\s*:\s*none/u.test(rule.body))) {
      problems.push(`${place} does not say animation: none, so the ring pulses where it must be static`);
    }
  }
  // 三处之外也不许自己开动画：环停下的地方只会越加越多，不会正好落在这三条上。
  for (const rule of cssRules(withoutMedia(css))) {
    for (const selector of rule.selectors) {
      if (!selector.endsWith(".st-working::after") || selector === ".st-working::after") continue;
      if (STATIC_RINGS.some((ring) => ring.where === selector)) continue;
      if (/animation\s*:\s*(?!none)/u.test(rule.body)) problems.push(`${selector} animates the ring where it must be static`);
    }
  }
  return problems;
}

/** 工作色不许过渡（用户 2026-12-10「完成一瞬间还有蓝色的工作动画」）：`.node.lit` 的蓝描边与蓝阴影、`.edge.tree.lit` 的蓝
 *  stroke 都要在离开 working 的那一帧就变回中性。过渡按变化后的样式挑属性，所以只要规则里写了含 `border-color`
 *  / `box-shadow` / `stroke` 的过渡（或 `all`），完成那一下就会先闪 120ms 蓝——这跟滞留一样，看着像胶囊先变、卡片后变。 */
function workPaintTransitions(css: string): string[] {
  const problems: string[] = [];
  const decl = (body: string, prop: string) =>
    new RegExp(`(?:^|;)\\s*${prop}\\s*:\\s*([^;]+)`, "u").exec(body)?.[1]?.trim() ?? null;
  const transitioned = (body: string): string[] => {
    const short = decl(body, "transition");
    const long = decl(body, "transition-property");
    return [
      ...(short === null ? [] : short.split(",").map((part) => part.trim().split(/\s+/u)[0] ?? "")),
      ...(long === null ? [] : long.split(",").map((part) => part.trim())),
    ].filter((prop) => prop !== "" && prop !== "none");
  };
  for (const rule of cssRules(css)) {
    for (const selector of rule.selectors) {
      const last = selector.split(/[\s>+~]+/u).pop() ?? "";
      const props = transitioned(rule.body);
      if (/\.node(?![\w-])/u.test(last) && props.some((prop) => prop === "all" || prop.startsWith("border") || prop === "box-shadow")) {
        problems.push(`${selector} transitions ${props.join(", ")}: a card border must go neutral in the same frame the chip leaves working`);
      }
      if (/\.edge(?![\w-])/u.test(last) && props.some((prop) => prop === "all" || prop === "stroke")) {
        problems.push(`${selector} transitions ${props.join(", ")}: a path must go grey in the same frame its node leaves working`);
      }
    }
  }
  return problems;
}

/** 带 `lit` 的卡片选择器，属性顺序不限：`.node.lit`、`.node[data-status="done"].lit` 都算。 */
const CARD_LIT = /(?:^|[\s>+~])\.node(?=[.[:])[^\s,>+~]*\.lit\b/u;

function flowStatusColors(css: string): string[] {
  const problems: string[] = [];
  for (const rule of cssRules(css)) {
    for (const selector of rule.selectors) {
      // 标志框：只许 working 有状态色。
      if (/\.badge\b/u.test(selector) && !/data-status="working"/u.test(selector) && STATUS_COLOR.test(rule.body)) {
        problems.push(`${selector} colours the agent badge outside working, so only working logos stand out`);
      }
      // 卡片本身：整圈蓝只给工作中的卡片（等待中、空闲、完成的上级都不围）。
      // 认选择器不靠字面顺序：`.node[data-status="done"].lit` 也是带 lit 的卡片；
      // `:not(...)` 整段剥掉再找 working，否则 `.node.lit:not([data-status="working"])` 会被当成合规（评审 P2-4）。
      const positive = selector.replace(/:not\([^()]*\)/gu, "");
      if (CARD_LIT.test(selector) && !/data-status="working"/u.test(positive) && /box-shadow|border-color/u.test(rule.body) && STATUS_COLOR.test(rule.body)) {
        problems.push(`${selector} surrounds the card with the working colour, but only a working card may be ringed`);
      }
      const inner = /\.(?:badge|state|sub|l1|l2|name)\b/u.test(selector);
      if (/data-status="waiting"/u.test(selector) && !inner && !/:not\(\[data-status="waiting"\]\)/u.test(selector) && /border-color|box-shadow|background/u.test(rule.body) && STATUS_COLOR.test(rule.body)) {
        problems.push(`${selector} paints a waiting card itself; the blue belongs in its chip`);
      }
    }
  }
  return problems;
}

/** 等待中的字形是 lucide 的 `Circle` 实心填充（`solid` 里含 waiting），不是沙漏（用户 2026-12-10）。 */
function waitingGlyph(sources: Source[]): string[] {
  const problems: string[] = [];
  for (const source of sources) {
    if (!source.file.endsWith("widgets/statusGlyph.tsx")) continue;
    const text = code(source.text);
    if (/Hourglass/u.test(text)) problems.push(`${source.file}: still imports Hourglass, but waiting is a blue dot`);
    const icons = /const ICONS[^=]*=\s*\{([\s\S]*?)\}/u.exec(text)?.[1] ?? "";
    if (!/waiting:\s*Circle\b/u.test(icons)) problems.push(`${source.file}: waiting is not the Circle glyph`);
    const solid = /const solid\s*=\s*([^;]+);/u.exec(text)?.[1] ?? "";
    if (!/"waiting"/u.test(solid)) problems.push(`${source.file}: waiting is not filled, so it is not a dot`);
  }
  return problems;
}

test("in-duty rows fade without an ellipsis and without borrowing the over-limit color", () => {
  // 真代码：在岗树里没有任何「…」；淡出标记不叫 `over`、也不出现在染色规则里。造出来的 CSS / 源码先证明
  // 这条能失败（包括评审指出的两种绕过写法）。
  const css = readCss();
  const sources = readSources();
  assert.deepEqual(instanceEllipsis(css), []);
  assert.deepEqual(fadeUsesOverClass(sources), []);
  const marker = fadeMarkerClass(sources);
  assert.equal(marker, "faded");
  assert.deepEqual(fadeMarkerIsColored(css, marker ?? ""), []);
  const fake = [
    ".row .name { overflow: hidden; text-overflow: ellipsis; }",
    ".row.inst .name, .row.grp .name { text-overflow: clip; }",
    ".inst-open { text-overflow: ellipsis; }",
    ".row.inst.shell .mono { text-overflow: ellipsis; }",
    ".node .name { text-overflow: ellipsis; }",
  ].join("\n");
  assert.deepEqual(instanceEllipsis(fake), [
    ".inst-open still says text-overflow: ellipsis",
  ]);
  assert.deepEqual(instanceEllipsis(".row.grp.has-doing .name { text-overflow: ellipsis; }"), [
    ".row.grp.has-doing .name still says text-overflow: ellipsis",
  ]);
  // 共用规则 `.row .name` 的 ellipsis 靠更具体的 `clip` 盖回去：整条删掉，两种在岗行都会出现「…」。
  assert.deepEqual(instanceEllipsis(".row .name { text-overflow: ellipsis; }"), [
    ".row .name still says text-overflow: ellipsis and .row.inst, .row.grp has no more specific clip rule, so those in-duty names would show …",
  ]);
  // 只盖住实例行的一半也会漏：组头的名字又会出现「…」（评审第二轮 P2-A）。
  assert.deepEqual(
    instanceEllipsis(".row .name { text-overflow: ellipsis; }\n.row.inst .name { text-overflow: clip; }"),
    [
      ".row .name still says text-overflow: ellipsis and .row.grp has no more specific clip rule, so those in-duty names would show …",
    ],
  );
  // 挪到和名字无关的选择器上不算数：组头依旧没被盖住。
  assert.deepEqual(
    instanceEllipsis(
      ".row .name { text-overflow: ellipsis; }\n.row.inst .twisty { text-overflow: clip; }\n.row.grp .twisty { text-overflow: clip; }",
    ),
    [
      ".row .name still says text-overflow: ellipsis and .row.inst, .row.grp has no more specific clip rule, so those in-duty names would show …",
    ],
  );
  assert.deepEqual(
    instanceEllipsis(
      ".row .name { text-overflow: ellipsis; }\n.row.inst .name { text-overflow: clip; }\n.row.grp .name { text-overflow: clip; }",
    ),
    [],
  );
  assert.deepEqual(
    fadeUsesOverClass([
      {
        file: "shell/Instances.tsx",
        text: 'className={["fade", className, overflowing ? "over" : ""].join(" ")}',
      },
    ]),
    ['shell/Instances.tsx: fade marks the line with "over"'],
  );
  assert.deepEqual(
    fadeUsesOverClass([
      { file: "shell/Instances.tsx", text: 'const c = "fade" + (overflowing ? " over" : "");' },
    ]),
    ['shell/Instances.tsx: fade marks the line with "over"'],
  );
  assert.deepEqual(
    fadeUsesOverClass([
      {
        file: "shell/Instances.tsx",
        text: 'className={["fade", className, overflowing ? "faded" : ""].join(" ")}',
      },
    ]),
    [],
  );
  assert.deepEqual(fadeMarkerIsColored(".faint.faded { color: var(--b); }", "faded"), [
    ".faint.faded paints .faded, so a faded line changes color",
  ]);
  assert.deepEqual(fadeMarkerIsColored(".faded { -webkit-mask-image: linear-gradient(to right, #000, transparent); }", "faded"), []);
});

test("switching tabs changes the selected tab in one frame, only the hover background fades", () => {
  assert.deepEqual(tabSelectionTransitions(readCss()), []);
  // 反例：#411 原来的写法（底色、文字、悬停底 opacity 都过渡；选中 ::before 用 background: none）。
  const old = [
    ".sheet-tab { color: red; transition: background-color 120ms, color 120ms; }",
    ".sheet-tab::before { background: red; opacity: 0; transition: opacity 120ms; }",
    ".sheet-tab::after { opacity: 0; transition: opacity 120ms; }",
    ".sheet-tab.on::before { background: none; opacity: 1; }",
    ".sheet-tab-glyph { transition: color 120ms; }",
  ].join("\n");
  assert.deepEqual(tabSelectionTransitions(old), [
    ".sheet-tab transitions background-color, color: only .sheet-tab::before may transition, and only background-color",
    ".sheet-tab::before transitions opacity: only .sheet-tab::before may transition, and only background-color",
    ".sheet-tab::after transitions opacity: only .sheet-tab::before may transition, and only background-color",
    ".sheet-tab-glyph transitions color: only .sheet-tab::before may transition, and only background-color",
    ".sheet-tab::before uses the background shorthand; write background-color so the selected and resting ::before can be compared",
    ".sheet-tab.on::before uses the background shorthand; write background-color so the selected and resting ::before can be compared",
    ".sheet-tab.on::before does not say transition: none, so a hovered tab fades its hover background out after it is selected",
  ]);
  const good = [
    ".sheet-tab::before { background-color: transparent; transition: background-color 120ms; }",
    ".sheet-tab:not(.on):hover::before { background-color: red; }",
    ".sheet-tab.on::before { background-color: transparent; transition: none; }",
  ];
  assert.deepEqual(tabSelectionTransitions(good.join("\n")), []);
  // 选中的 ::before 底色和静止时不同：失去选中时会过渡出来。
  assert.deepEqual(tabSelectionTransitions([good[0], good[1], ".sheet-tab.on::before { background-color: blue; transition: none; }"].join("\n")), [
    ".sheet-tab.on::before background-color (blue) differs from the resting .sheet-tab::before (transparent); make them equal so the old tab has nothing to fade when it loses selection",
  ]);
  // 写成 longhand 或 CSS 动画也要拦（评审 P2-1）。
  assert.deepEqual(tabSelectionTransitions([...good, ".sheet-tab { transition-property: color; transition-duration: 120ms; }"].join("\n")), [
    ".sheet-tab transitions color: only .sheet-tab::before may transition, and only background-color",
  ]);
  assert.deepEqual(tabSelectionTransitions([...good, ".sheet-tab.on::after { animation: fade 120ms; }"].join("\n")), [
    ".sheet-tab.on::after runs animation fade 120ms: tab selection changes in one frame; move position motion to workspace/view/tabMotion.ts",
  ]);
  assert.deepEqual(tabSelectionTransitions([...good, ".sheet-tab-glyph { animation-name: fade; }"].join("\n")), [
    ".sheet-tab-glyph runs animation fade: tab selection changes in one frame; move position motion to workspace/view/tabMotion.ts",
  ]);
  assert.deepEqual(tabSelectionTransitions([...good, ".sheet-tab::before { transition-property: background-color; }"].join("\n")), []);
});

test("only a working node colours its agent logo, and no working glow surrounds a waiting card", () => {
  assert.deepEqual(flowStatusColors(readCss()), []);
  // 反例：#296 的写法（等待中 / 已完成也染标志框、等待中的卡片跟着 lit 整圈变蓝）。
  const fake = [
    '.node[data-status="working"] .badge { border-color: color-mix(in srgb, var(--w) 55%, var(--line2)); }',
    '.node[data-status="waiting"] .badge { border-color: color-mix(in srgb, var(--w) 65%, var(--line2)); }',
    '.node[data-status="done"] .badge { border-color: color-mix(in srgb, var(--d) 75%, transparent); }',
    ".node.lit { border-color: var(--flow-lit); box-shadow: 0 0 0 .5px var(--flow-lit); }",
    '.node.lit:not([data-status="waiting"]) { border-color: var(--flow-lit); box-shadow: 0 0 0 .5px var(--flow-lit); }',
    // 两种故意绕过的写法（评审 P2-4）：working 藏在 `:not` 里、属性写在 `.lit` 前面。
    '.node.lit:not([data-status="working"]) { border-color: var(--flow-lit); }',
    '.node[data-status="done"].lit { box-shadow: 0 0 0 .5px var(--flow-lit); }',
    '.node[data-status="waiting"] { border-color: var(--w); }',
  ].join("\n");
  // 第二行是上一版的写法：它只在「两边算出的等待中一致」时才不围蓝，快照缺地址时会围（评审第三轮 P0-1）。
  assert.deepEqual(flowStatusColors(fake), [
    '.node[data-status="waiting"] .badge colours the agent badge outside working, so only working logos stand out',
    '.node[data-status="done"] .badge colours the agent badge outside working, so only working logos stand out',
    ".node.lit surrounds the card with the working colour, but only a working card may be ringed",
    '.node.lit:not([data-status="waiting"]) surrounds the card with the working colour, but only a working card may be ringed',
    '.node.lit:not([data-status="working"]) surrounds the card with the working colour, but only a working card may be ringed',
    '.node[data-status="done"].lit surrounds the card with the working colour, but only a working card may be ringed',
    '.node[data-status="waiting"] paints a waiting card itself; the blue belongs in its chip',
  ]);
  // 胶囊照旧是蓝的（等待中仍要蓝色）；`lit` 的整圈蓝只挂在工作中。
  const good = [
    '.node[data-status="working"] .state, .node[data-status="waiting"] .state { color: var(--w); }',
    '.node.lit[data-status="working"] { border-color: var(--flow-lit); box-shadow: 0 0 0 .5px var(--flow-lit); }',
  ].join("\n");
  assert.deepEqual(flowStatusColors(good), []);
});

test("working keeps a ring around the dot while waiting is a plain dot (PLAN §4.8)", () => {
  assert.deepEqual(workingRing(readCss()), []);
  assert.deepEqual(waitingGlyph(readSources()), []);
  // 三处必须静止的地方逐条点名：删掉其中任意一条的 `animation: none`，都得红（按后缀猜的写法在这里看不见
  // `.flow-legend .st-working::after`，评审 P1-1）。
  const staticRing = "inset: -2px; border-width: 1px; animation: none; opacity: .55;";
  const ringCss = (bodies: [string, string, string]) =>
    [
      '.st-working::after { content: ""; animation: st-working-pulse 1.4s ease-out infinite; }',
      `.flow-legend .st-working::after { ${bodies[0]} }`,
      `.node .state .st-working::after { ${bodies[1]} }`,
      `@media (prefers-reduced-motion: reduce) { .st-working::after { ${bodies[2]} } }`,
    ].join("\n");
  assert.deepEqual(workingRing(ringCss([staticRing, staticRing, staticRing])), []);
  assert.deepEqual(workingRing(ringCss(["inset: -2px; opacity: .55;", staticRing, staticRing])), [
    ".flow-legend .st-working::after does not say animation: none, so the ring pulses where it must be static",
  ]);
  assert.deepEqual(workingRing(ringCss([staticRing, "inset: -2px; opacity: .55;", staticRing])), [
    ".node .state .st-working::after does not say animation: none, so the ring pulses where it must be static",
  ]);
  assert.deepEqual(workingRing(ringCss([staticRing, staticRing, "inset: -2px; opacity: .55;"])), [
    ".st-working::after inside @media (prefers-reduced-motion: reduce) does not say animation: none, so the ring pulses where it must be static",
  ]);
  assert.deepEqual(workingRing(ringCss([staticRing, staticRing, "inset: -2px; display: none;"])), [
    ".st-working::after inside @media (prefers-reduced-motion: reduce) hides the working ring instead of stopping it",
    ".st-working::after inside @media (prefers-reduced-motion: reduce) does not say animation: none, so the ring pulses where it must be static",
  ]);
  assert.deepEqual(workingRing(".flow-legend .st-working::after { display: none; }"), [
    ".st-working::after is gone, so working and waiting draw the same dot",
    ".st-working::after no longer runs st-working-pulse, so nothing marks working as alive",
    ".flow-legend .st-working::after hides the working ring instead of stopping it",
    ".flow-legend .st-working::after does not say animation: none, so the ring pulses where it must be static",
    ".node .state .st-working::after is missing, so the ring pulses where it must be static",
    ".st-working::after inside @media (prefers-reduced-motion: reduce) is missing, so the ring pulses where it must be static",
  ]);
  assert.deepEqual(workingRing(".st-working::after { animation: none; }"), [
    ".st-working::after no longer runs st-working-pulse, so nothing marks working as alive",
    ".flow-legend .st-working::after is missing, so the ring pulses where it must be static",
    ".node .state .st-working::after is missing, so the ring pulses where it must be static",
    ".st-working::after inside @media (prefers-reduced-motion: reduce) is missing, so the ring pulses where it must be static",
  ]);
  // 三处之外另加一条自己带动画的规则，也算漏网。
  assert.deepEqual(workingRing(`${ringCss([staticRing, staticRing, staticRing])}\n.node .st-working::after { animation: st-working-pulse 1s infinite; }`), [
    ".node .st-working::after animates the ring where it must be static",
  ]);
  const fakeGlyph = [{ file: "widgets/statusGlyph.tsx", text: 'import { Hourglass } from "lucide-react";\nconst ICONS = { waiting: Hourglass };\nconst solid = name === "done";' }];
  assert.deepEqual(waitingGlyph(fakeGlyph), [
    "widgets/statusGlyph.tsx: still imports Hourglass, but waiting is a blue dot",
    "widgets/statusGlyph.tsx: waiting is not the Circle glyph",
    "widgets/statusGlyph.tsx: waiting is not filled, so it is not a dot",
  ]);
});

test("a card border goes neutral in the same frame the chip leaves working (PLAN §4.16)", () => {
  assert.deepEqual(workPaintTransitions(readCss()), []);
  // 反例：卡片规则里含 border 的过渡（#427 修好前 `.node` 是 `transition: border-color var(--flow-motion), …`），
  // 完成那一帧的蓝描边会先闪 120ms 才褪成中性。
  assert.deepEqual(workPaintTransitions(".node { transition: border-color var(--flow-motion), background-color var(--flow-motion); }"), [
    ".node transitions border-color, background-color: a card border must go neutral in the same frame the chip leaves working",
  ]);
  assert.deepEqual(workPaintTransitions(".node[role=link]:hover { transition: all 120ms; }"), [
    ".node[role=link]:hover transitions all: a card border must go neutral in the same frame the chip leaves working",
  ]);
  assert.deepEqual(workPaintTransitions(".node .badge { transition: border-color 120ms; }"), []);
  assert.deepEqual(workPaintTransitions(".node { transition: background-color var(--flow-motion), opacity var(--flow-motion); }"), []);
  // 工作中的蓝圈一半是 box-shadow（`.node.lit` 的 `0 0 0 .5px var(--flow-lit)`）：让它也过渡，
  // 完成那一帧就多出 120ms 的蓝阴影褪色（评审 P2-3）。
  assert.deepEqual(workPaintTransitions(".node.lit { transition-property: box-shadow; transition-duration: 120ms; }"), [
    ".node.lit transitions box-shadow: a card border must go neutral in the same frame the chip leaves working",
  ]);
  // 亮着的连线也是工作色（`.edge.tree.lit` 的 `stroke: var(--flow-lit)`）：`stroke` 一过渡，完成那一帧
  // 蓝色要多褪 120ms（用户 2026-12-10「完成一瞬间还有蓝色的工作动画」）。
  assert.deepEqual(workPaintTransitions(".flow-rf .edge.tree { transition: stroke var(--flow-motion); }"), [
    ".flow-rf .edge.tree transitions stroke: a path must go grey in the same frame its node leaves working",
  ]);
  assert.deepEqual(workPaintTransitions(".edge { transition: all 120ms; }"), [
    ".edge transitions all: a path must go grey in the same frame its node leaves working",
  ]);
  assert.deepEqual(workPaintTransitions(".edge.tree { transition: stroke-width var(--flow-motion); }"), []);
});

/** 顶栏的三段（左栏顶部、主区顶栏、右栏顶部）各自最后写下的 `background` / `border-bottom`（crew-rs#435）。 */
function chromeSegments(css: string): Record<string, { background: string | null; border: string | null }> {
  const segments: Record<string, { background: string | null; border: string | null }> = {
    header: { background: null, border: null },
    ".aside-head": { background: null, border: null },
    ".rail-head": { background: null, border: null },
  };
  const decl = (body: string, prop: string) => new RegExp(`(?:^|;)\\s*${prop}\\s*:\\s*([^;]+)`, "u").exec(body)?.[1]?.trim() ?? null;
  for (const rule of cssRules(css.replace(/\/\*[\s\S]*?\*\//gu, ""))) {
    for (const selector of rule.selectors) {
      const segment = segments[selector];
      if (segment === undefined) continue;
      segment.background = decl(rule.body, "background(?:-color)?") ?? segment.background;
      segment.border = decl(rule.body, "border-bottom") ?? segment.border;
    }
  }
  return segments;
}

test("the topbar segments over the sidebar, the tabs and the right rail share one chrome colour", () => {
  for (const [selector, segment] of Object.entries(chromeSegments(readCss()))) {
    assert.equal(segment.background, "var(--chrome)", `${selector} background`);
    assert.equal(segment.border, "1px solid var(--chrome-line)", `${selector} border-bottom`);
  }
  // 反例：#435 之前右栏顶部跟着 #rail 的 --panel，下边线是 --line。
  assert.deepEqual(chromeSegments(".rail-head { border-bottom: 1px solid var(--line); }")[".rail-head"], { background: null, border: "1px solid var(--line)" });
});

/** 只含数字、`px`、`+ - * /` 与括号的 CSS 长度算成 px（`calc()` 里的写法）；算不出来是 NaN。 */
function cssPx(value: string): number {
  const tokens = value.replace(/calc\(/gu, "(").replace(/px/gu, "").match(/\d+(?:\.\d+)?|[-+*/()]|\S/gu) ?? [];
  let at = 0;
  const atom = (): number => {
    const token = tokens[at++];
    if (token === "(") {
      const inner = sum();
      return tokens[at++] === ")" ? inner : Number.NaN;
    }
    if (token === "-") return -atom();
    return token !== undefined && /^\d/u.test(token) ? Number(token) : Number.NaN;
  };
  const product = (): number => {
    let acc = atom();
    while (tokens[at] === "*" || tokens[at] === "/") acc = tokens[at++] === "*" ? acc * atom() : acc / atom();
    return acc;
  };
  const sum = (): number => {
    let acc = product();
    while (tokens[at] === "+" || tokens[at] === "-") acc = tokens[at++] === "+" ? acc + product() : acc - product();
    return acc;
  };
  const result = sum();
  return at === tokens.length ? result : Number.NaN;
}

/**
 * 顶栏一行里要对齐的东西（crew-rs#440，用户 2026-12-10「左右侧边栏的按钮都要在这个中线上，包括 logo 也是」）：
 * 在哪一段（左栏顶部 `.aside-head`、主区顶栏 `header`、右栏顶部 `.rail-head`），以及从段往里一层层的盒子，
 * 每层列出管它的选择器（按层叠顺序，后面的覆盖前面的；按钮的 id 放最后，按 id 写的覆盖也算进来）；空列表是没有选择器的
 * 匿名盒子（「crew」字标那段文字）。
 */
/** crew logo 的高度：写在 `<svg height>` 上（`widgets/CrewLogo.tsx`），不在 CSS 里；下面的测试核对两边一致。 */
const LOGO_SVG_HEIGHT = 11;

const TOPBAR_ITEMS: readonly { name: string; segment: string; chain: readonly (readonly string[])[]; height?: number }[] = [
  { name: "#aside-toggle in .aside-head", segment: ".aside-head", chain: [[".icon-btn", "#aside-toggle"]] },
  { name: ".brand in .aside-head", segment: ".aside-head", chain: [[".brand"]] },
  { name: ".crew-logo in .brand", segment: ".aside-head", chain: [[".brand"], [".crew-logo"]], height: LOGO_SVG_HEIGHT },
  { name: "crew wordmark in .brand", segment: ".aside-head", chain: [[".brand"], []] },
  { name: "#aside-toggle in .tb-left", segment: "header", chain: [[".tb-left"], [".icon-btn", "#aside-toggle"]] },
  { name: "#new-tab", segment: "header", chain: [[".icon-btn", "#new-tab"]] },
  { name: "#rail-toggle in .tb-right", segment: "header", chain: [[".tb-right"], [".icon-btn", "#rail-toggle"]] },
  { name: "window buttons in header", segment: "header", chain: [[".win-buttons"]] },
  { name: ".rail-title in .rail-head", segment: ".rail-head", chain: [[".rail-title", ".rail-head .rail-title"]] },
  { name: "#rail-branch in .rail-head", segment: ".rail-head", chain: [[".icon-btn", ".icon-btn.tb-branch", ".rail-head .icon-btn.tb-branch", "#rail-branch"]] },
  { name: "#rail-toggle in .rail-head", segment: ".rail-head", chain: [[".icon-btn", "#rail-toggle"]] },
  { name: "window buttons in .rail-head", segment: ".rail-head", chain: [[".win-buttons", ".rail-head .win-buttons"]] },
];

/**
 * 按 CSS 算顶栏一行每样东西的竖直位置（crew-rs#440）：离所在那一段上边、下边（含下边线）各多少 px，中线离上边多少 px。
 * 只认各选择器最后写下的 `height`、`border-bottom`、`padding(-top|-bottom)`、`margin(-top|-bottom)`、`align-items` /
 * `align-self`，`var()` 从 `:root` 取；这几处都是 flex 一层套一层，够算。CSS 里没写高度的盒子（文字、logo、`.brand`）
 * 高度由内容定：拉满（stretch）的铺满父盒，其余按 `sample` 给的高度放，换不同高度都居中才算居中；最里层写了 `height` 的
 * （logo 的 `<svg height>`）用它。这里只看盒子；字形墨迹（全大写标题、小写字标）在浏览器里量，见 verify-crew `ws-topbar-align`。
 */
function topbarItemRows(css: string, sample = 16): Record<string, { top: number; bottom: number; mid: number }> {
  const decls = new Map<string, Map<string, string>>();
  for (const rule of cssRules(css.replace(/\/\*[\s\S]*?\*\//gu, ""))) {
    for (const selector of rule.selectors) {
      const map = decls.get(selector) ?? new Map<string, string>();
      for (const part of rule.body.split(";")) {
        const colon = part.indexOf(":");
        if (colon <= 0) continue;
        const prop = part.slice(0, colon).trim();
        // 简写写在后面就冲掉前面的单写（同浏览器的层叠顺序）。
        if (prop === "padding" || prop === "margin") for (const side of ["top", "bottom"]) map.delete(`${prop}-${side}`);
        map.set(prop, part.slice(colon + 1).trim());
      }
      decls.set(selector, map);
    }
  }
  const root = decls.get(":root") ?? new Map<string, string>();
  const resolve = (value: string): string => {
    let out = value;
    for (let depth = 0; depth < 8 && out.includes("var("); depth++) out = out.replace(/var\((--[\w-]+)\)/gu, (_, name: string) => root.get(name) ?? "NaN");
    return out;
  };
  /** 一层盒子的声明：几个选择器按顺序叠起来；简写盖掉前面选择器里的单写。 */
  const level = (selectors: readonly string[]) => {
    const merged = new Map<string, string>();
    for (const selector of selectors) {
      for (const [prop, value] of decls.get(selector) ?? []) {
        if (prop === "padding" || prop === "margin") for (const side of ["top", "bottom"]) merged.delete(`${prop}-${side}`);
        merged.set(prop, value);
      }
    }
    return merged;
  };
  /** `padding` / `margin` 的上、下：单写还在就是它写在简写之后（简写会删掉前面的单写），否则取简写的第 1、3 个值。 */
  const edges = (box: Map<string, string>, prop: "padding" | "margin") => {
    const parts = resolve(box.get(prop) ?? "0").split(/\s+(?![^(]*\))/u);
    const top = box.get(`${prop}-top`) ?? parts[0] ?? "0";
    const bottom = box.get(`${prop}-bottom`) ?? parts[2] ?? parts[0] ?? "0";
    return { top: cssPx(resolve(top)), bottom: cssPx(resolve(bottom)) };
  };
  const out: Record<string, { top: number; bottom: number; mid: number }> = {};
  for (const item of TOPBAR_ITEMS) {
    const segment = level([item.segment]);
    const height = cssPx(resolve(segment.get("height") ?? "NaN"));
    const segmentPad = edges(segment, "padding");
    const borderBottom = cssPx(/^(\S+)/u.exec(resolve(segment.get("border-bottom") ?? "0"))?.[1] ?? "0");
    // 父盒的内容区 [from, to] 与它给子项的对齐方式；一层层往里放。
    let from = segmentPad.top;
    let to = height - borderBottom - segmentPad.bottom;
    let align = segment.get("align-items") ?? "stretch";
    let top = Number.NaN;
    let size = Number.NaN;
    item.chain.forEach((selectors, depth) => {
      const box = level(selectors);
      const margin = edges(box, "margin");
      const self = box.get("align-self") ?? align;
      const fixed = depth === item.chain.length - 1 && item.height !== undefined ? `${item.height}px` : box.get("height");
      // 没写高度的盒子：外层比里层高一截，免得样本高度大过父盒。
      size = fixed !== undefined ? cssPx(resolve(fixed)) : self === "stretch" ? to - from - margin.top - margin.bottom : sample + 8 * (item.chain.length - 1 - depth);
      top =
        self === "center"
          ? from + margin.top + (to - from - margin.top - margin.bottom - size) / 2
          : self === "flex-end" || self === "end"
            ? to - margin.bottom - size
            : from + margin.top;
      const pad = edges(box, "padding");
      from = top + pad.top;
      to = top + size - pad.bottom;
      align = box.get("align-items") ?? "stretch";
    });
    out[item.name] = { top, bottom: height - top - size, mid: top + size / 2 };
  }
  return out;
}

/** 顶栏一行的毛病：中线不一（差 > 0.5px）、在自己那一段里不居中（离上下边差 > 1px）；没写高度的按两种样本高度各算一遍。 */
function topbarItemProblems(css: string): string[] {
  const problems: string[] = [];
  for (const sample of [12, 22]) {
    const rows = topbarItemRows(css, sample);
    const mids = Object.values(rows).map((row) => row.mid);
    if (!(Math.max(...mids) - Math.min(...mids) <= 0.5)) problems.push(`midlines differ: ${Object.keys(rows).map((name, i) => `${name} ${mids[i]}`).join(", ")}`);
    for (const [name, row] of Object.entries(rows)) {
      if (!(Math.abs(row.top - row.bottom) <= 1)) problems.push(`${name} is not centred: ${row.top}px from the top, ${row.bottom}px from the bottom`);
    }
  }
  return [...new Set(problems)];
}

/** 毛病里点到名的那几样（反例只比对谁不居中，不比对具体 px，样本高度一换数字就变）。 */
function offCentre(problems: string[]): string[] {
  return [...new Set(problems.flatMap((problem) => /^(.+) is not centred/u.exec(problem)?.[1] ?? []))];
}

test("everything on the topbar row is vertically centred in it, on one midline", () => {
  const logo = readFileSync(fileURLToPath(new URL("./widgets/CrewLogo.tsx", import.meta.url)), "utf8");
  assert.match(logo, new RegExp(`height=\\{${LOGO_SVG_HEIGHT}\\}`, "u"), "LOGO_SVG_HEIGHT follows <svg height> in CrewLogo.tsx");
  assert.deepEqual(topbarItemRows(readCss())[".crew-logo in .brand"], { top: 14, bottom: 15, mid: 19.5 });
  assert.deepEqual(topbarItemProblems(readCss()), []);
  assert.deepEqual(topbarItemRows(readCss())["#new-tab"], { top: 6.5, bottom: 7.5, mid: 19.5 });
  // 反例：#435 之前，「+」跟着贴底的标签走，比另外几个低 4.5px。
  const plusOnTabs = "#new-tab { align-self: flex-end; margin: 0 0 calc((var(--tab-h) - var(--icon)) / 2 - 1px) 0; }";
  const plusProblems = topbarItemProblems(readCss() + plusOnTabs);
  assert.deepEqual(offCentre(plusProblems), ["#new-tab"]);
  assert.ok(plusProblems.some((problem) => problem.startsWith("midlines differ") && problem.includes("#new-tab 24")), plusProblems.join("\n"));
  // 反例：#435 把另外几样压到标签中线上（右栏的窗口按钮用负外边距抵回），中线一致了，但都贴着下边线（用户 2026-12-10，crew-rs#440）。
  const allOnTabs = `:root { --bar-pad: calc(var(--topbar-h) - var(--tab-h) + 1px); } .aside-head, .rail-head, .tb-left, .tb-right { padding-top: var(--bar-pad); } .rail-head .win-buttons { margin-top: calc(-1 * var(--bar-pad)); } ${plusOnTabs}`;
  assert.deepEqual(
    offCentre(topbarItemProblems(readCss() + allOnTabs)),
    TOPBAR_ITEMS.map((item) => item.name).filter((name) => !name.startsWith("window buttons")),
  );
  // 反例：只有一样偏了也要红——logo 往下挪 3px、右栏标题贴顶、字标所在的 `.brand` 贴底。
  assert.deepEqual(offCentre(topbarItemProblems(`${readCss()} .crew-logo { margin-top: 3px; }`)), [".crew-logo in .brand"]);
  assert.deepEqual(offCentre(topbarItemProblems(`${readCss()} .rail-head .rail-title { align-self: flex-start; }`)), [".rail-title in .rail-head"]);
  assert.deepEqual(offCentre(topbarItemProblems(`${readCss()} .brand { align-self: flex-end; }`)), [".brand in .aside-head", ".crew-logo in .brand", "crew wordmark in .brand"]);
  // 反例：按 id 写的覆盖（评审第二轮 P2-2：原来只认类选择器，`#rail-toggle { margin-top: 8px }` 是绿的）。
  assert.deepEqual(offCentre(topbarItemProblems(`${readCss()} #rail-toggle { margin-top: 8px; }`)), ["#rail-toggle in .tb-right", "#rail-toggle in .rail-head"]);
  assert.deepEqual(offCentre(topbarItemProblems(`${readCss()} #aside-toggle { margin-top: 8px; } #rail-branch { margin-top: 8px; }`)), ["#aside-toggle in .aside-head", "#aside-toggle in .tb-left", "#rail-branch in .rail-head"]);
});

/**
 * 右栏顶部一行放不下时谁让（crew-rs#435 评审 P0-1）：标题不缩、分支按钮能缩且留得下图标、带窗口按钮很窄时分支按钮
 * 不画。返回缺了的那几条。实际几何（桌面宽度、长分支名）由 #435 报告里的浏览器脚本量。
 */
/** 右栏标题「CHANGES」在 11.5px 大写下的实测宽度（headless Chromium，#435）。 */
const RAIL_TITLE_PX = 62;

function railHeadFits(css: string): string[] {
  const plain = css.replace(/\/\*[\s\S]*?\*\//gu, "");
  const body = (selector: string) =>
    cssRules(plain.replace(/@container[^{]*\{([^{}]*\{[^{}]*\})\s*\}/gu, ""))
      .filter((rule) => rule.selectors.includes(selector))
      .map((rule) => rule.body)
      .join(";");
  const problems: string[] = [];
  if (!/flex\s*:\s*1 0 auto/u.test(body(".rail-head .rail-title"))) problems.push("title must not shrink");
  const branch = body(".rail-head .icon-btn.tb-branch");
  if (!/flex\s*:\s*0 1 auto/u.test(branch) || !/min-width\s*:\s*28px/u.test(branch)) problems.push("branch must shrink down to its icon");
  if (!/container\s*:\s*rail-head \/ inline-size/u.test(body(".rail-head"))) problems.push("rail head must be a size container");
  const hide = /@container rail-head \(max-width: (\d+)px\)\s*\{\s*\.rail-head:has\(\.win-buttons\) \.tb-branch\s*\{\s*display:\s*none;?\s*\}\s*\}/u.exec(plain);
  if (hide === null) {
    problems.push("branch must hide when the window buttons leave no room");
    return problems;
  }
  // 阈值不能小于这一行在只剩图标时的内容宽度（评审 P1-3：少算一个间距，右栏 288–295 时「关闭」伸出窗口）。
  // 标题宽度量不出来，按英文「CHANGES」实测 62px；其余都从 CSS 读。
  const px = (text: string, re: RegExp) => Number(re.exec(text)?.[1] ?? Number.NaN);
  const gap = px(body(".rail-head"), /(?:^|;)\s*gap\s*:\s*(\d+)px/u);
  const icon = px(plain, /--icon:\s*(\d+)px/u);
  const win = px(body(".win-button"), /(?:^|;)\s*width\s*:\s*(\d+)px/u);
  const winGap = px(body(".rail-head .win-buttons"), /margin-left\s*:\s*(\d+)px/u);
  const need = RAIL_TITLE_PX + gap + 28 + gap + icon + gap + winGap + 3 * win;
  if (!(Number(hide[1]) >= need)) problems.push(`branch hides below ${hide[1]}px but the row needs ${need}px`);
  return problems;
}

test("the right rail header keeps its title and buttons inside the rail when space runs out", () => {
  assert.deepEqual(railHeadFits(readCss()), []);
  // 反例：评审 P1-3，阈值 273 少算了一个间距。
  assert.deepEqual(railHeadFits(readCss().replace("(max-width: 290px)", "(max-width: 273px)")), ["branch hides below 273px but the row needs 282px"]);
  // 反例：#435 第一版，分支按钮 flex: none、标题可以压到 0。
  assert.deepEqual(railHeadFits(".rail-head .rail-title { flex: 1; min-width: 0; } .icon-btn.tb-branch { width: auto; }"), [
    "title must not shrink",
    "branch must shrink down to its icon",
    "rail head must be a size container",
    "branch must hide when the window buttons leave no room",
  ]);
});
