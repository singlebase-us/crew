#!/usr/bin/env node
// 对外文档译本的检查与状态：中文是源，英文译本在 docs/en/（流程见 docs/i18n/README.md）。
//
//   node scripts/i18n.mjs check [--root <仓库根>]                          结构与链接，失败 exit 1
//   node scripts/i18n.mjs status [--strict [<译本>…]] [--root <仓库根>]    列出过期的译本
//   node scripts/i18n.mjs literal-diff <base> [--include-tests] [--root <仓库根>]
//                                                   Rust 翻译只改字面量的守门检查，有代码改动 exit 1
//
// check 只判结构：头部、源文件存在、相对链接与锚点能解析、代码块与标题数同源文件一致。
// 源文件改了算「过期」，由 status 报告，不阻塞提交；只有 README.md 的过期卡发布
// （make i18n-release-check）。--root 给演示和临时样例用，默认是仓库根。
//
// literal-diff 把相对 <base> 改动过的 .rs 文件（含未提交、未跟踪的）和 base 比较：遮掉字符串 /
// 字符字面量与注释、忽略空白和 rustfmt 因字面量长短而做的换行后，剩下的代码差异逐文件列出。
// 默认跳过 tests/ 与 */tests.rs。译员（PLAN i18n C1–C7）交付前跑，输出必须为空。

import { execFileSync } from "node:child_process";
import { createHash } from "node:crypto";
import { existsSync, readFileSync, statSync } from "node:fs";
import { dirname, join, posix, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const REPO_ROOT = resolve(dirname(fileURLToPath(import.meta.url)), "..");
const TARGETS = "docs/i18n/targets.txt";
const HEADER = /^<!-- i18n: source=(\S+) source-sha256=([0-9a-f]{12}) source-commit=([0-9a-f]{7,40}) -->$/;
const LINK = /!?\[([^\]]*)\]\(([^)\s]+)\)/g;
const USAGE = [
  "用法：",
  "  node scripts/i18n.mjs check [--root <仓库根>]",
  "  node scripts/i18n.mjs status [--strict [<译本>…]] [--root <仓库根>]",
  "  node scripts/i18n.mjs literal-diff <base> [--include-tests] [--root <仓库根>]",
].join("\n");

class UsageError extends Error {}

function absPath(root, relPath) {
  return join(root, ...relPath.split("/"));
}

function sha256(text) {
  return createHash("sha256").update(text).digest("hex");
}

function readText(path) {
  return readFileSync(path, "utf8").replace(/\r\n/g, "\n");
}

function isFile(path) {
  return existsSync(path) && statSync(path).isFile();
}

function readTargets(root) {
  const path = absPath(root, TARGETS);
  if (!isFile(path)) return { registry: null, errors: [`缺登记表：${TARGETS}`] };
  const errors = [];
  const rows = [];
  readText(path)
    .split("\n")
    .forEach((line, index) => {
      const text = line.trim();
      if (text === "" || text.startsWith("#")) return;
      const fields = text.split(/\s+/);
      if (fields.length !== 2) {
        errors.push(`${TARGETS}:${index + 1}: 每行是「<源文件> <译本>」两列，这里 ${fields.length} 列`);
      } else {
        rows.push({ source: fields[0], translation: fields[1], line: index + 1 });
      }
    });
  const seen = new Map();
  for (const row of rows) {
    for (const path of [row.source, row.translation]) {
      if (seen.has(path)) errors.push(`${TARGETS}:${row.line}: ${path} 与第 ${seen.get(path)} 行重复`);
      else seen.set(path, row.line);
    }
  }
  return {
    registry: {
      rows,
      sources: new Set(rows.map((row) => row.source)),
      translations: new Set(rows.map((row) => row.translation)),
    },
    errors,
  };
}

// GitHub 的标题锚点：去掉行内标记与标点、空格换连字符；全角标点、反引号、点号都不留。
function slugify(heading) {
  return heading
    .replace(/`/g, "")
    .replace(/!?\[([^\]]*)\]\([^)]*\)/g, "$1")
    .replace(/[*~]/g, "")
    .toLowerCase()
    .replace(/[^\p{L}\p{N}\s_-]/gu, "")
    .trim()
    .replace(/\s+/g, "-");
}

// 同名标题按 GitHub 的规则加 -1、-2。
function slugsOf(headings) {
  const used = new Set();
  const count = new Map();
  for (const heading of headings) {
    const base = slugify(heading.text);
    let slug = base;
    while (used.has(slug)) {
      const next = (count.get(base) ?? 0) + 1;
      count.set(base, next);
      slug = `${base}-${next}`;
    }
    used.add(slug);
  }
  return used;
}

// 一次扫描拿到标题、围栏代码块、行内链接；围栏里的内容不当标题也不当链接。
function scanMarkdown(text) {
  const headings = [];
  const fences = [];
  const links = [];
  let open = null;
  text.split("\n").forEach((line, index) => {
    const fence = /^(`{3,}|~{3,})(.*)$/.exec(line.trimStart());
    if (fence) {
      if (open === null) {
        open = { marker: fence[1][0], info: fence[2].trim(), body: [], line: index + 1 };
      } else if (fence[1][0] === open.marker) {
        fences.push(open);
        open = null;
      }
      return;
    }
    if (open !== null) {
      open.body.push(line);
      return;
    }
    const heading = /^(#{1,6})\s+(.*)$/.exec(line);
    if (heading) headings.push({ level: heading[1].length, text: heading[2].trim(), line: index + 1 });
    for (const match of line.matchAll(LINK)) {
      // 链接后面的文字也在这一行，切片只在行内做（行首偏移不等于全文偏移）。
      const end = match.index + match[0].length;
      links.push({ target: match[2], line: index + 1, after: line.slice(end, end + 12) });
    }
  });
  return { headings, fences, links };
}

function decodeAnchor(raw) {
  try {
    return decodeURIComponent(raw);
  } catch {
    return raw;
  }
}

function checkTranslation(root, row, registry, failures) {
  const sourceText = readText(absPath(root, row.source));
  const text = readText(absPath(root, row.translation));
  const where = (line) => `${row.translation}:${line}`;

  // 头部：第一行，source 与登记表一致，用的是 12 位十六进制。
  const firstLine = text.split("\n", 1)[0].trim();
  const header = HEADER.exec(firstLine);
  if (!header) {
    failures.push(
      `${where(1)}: 第一行必须是译本头部 <!-- i18n: source=${row.source} source-sha256=<12 位十六进制> source-commit=<提交> -->`,
    );
  } else if (header[1] !== row.source) {
    failures.push(`${where(1)}: 头部 source=${header[1]} 与登记表不符（应为 ${row.source}）`);
  }

  const source = scanMarkdown(sourceText);
  const translation = scanMarkdown(text);

  // 标题数与源文件相同。
  if (translation.headings.length !== source.headings.length) {
    failures.push(
      `${row.translation}: 标题 ${translation.headings.length} 个，源文件 ${row.source} 有 ${source.headings.length} 个`,
    );
  }

  // 代码块与源文件逐字相同（起始行与正文都比）。
  if (translation.fences.length !== source.fences.length) {
    failures.push(
      `${row.translation}: 代码块 ${translation.fences.length} 个，源文件 ${row.source} 有 ${source.fences.length} 个`,
    );
  } else {
    source.fences.forEach((expected, at) => {
      const actual = translation.fences[at];
      if (actual.info !== expected.info) {
        failures.push(
          `${where(actual.line)}: 代码块起始行应逐字照抄 ${row.source}:${expected.line}（\`\`\`${expected.info}）`,
        );
        return;
      }
      const expectedBody = expected.body.join("\n");
      const actualBody = actual.body.join("\n");
      if (actualBody !== expectedBody) {
        const diffLine = actual.body.findIndex((line, i) => line !== expected.body[i]);
        const offset = diffLine === -1 ? 0 : diffLine + 1;
        failures.push(
          `${where(actual.line)}: 代码块内容应逐字照抄 ${row.source}:${expected.line}（第 ${offset} 行不同）`,
        );
      }
    });
  }

  // 相对链接与锚点：以译本所在目录为基准解析。
  for (const link of translation.links) {
    if (/^(https?:|mailto:|tel:)/.test(link.target)) continue;
    const hash = link.target.indexOf("#");
    const pathPart = hash === -1 ? link.target : link.target.slice(0, hash);
    const anchor = hash === -1 ? null : decodeAnchor(link.target.slice(hash + 1));
    if (pathPart === "" && (anchor === null || anchor === "")) continue;

    let targetFile = row.translation;
    if (pathPart !== "") {
      if (pathPart.startsWith("/")) {
        failures.push(`${where(link.line)}: 链接 ${link.target} 用的是绝对路径；文档里的链接一律从译本所在目录写相对路径`);
        continue;
      }
      targetFile = posix.normalize(posix.join(posix.dirname(row.translation), pathPart));
      if (targetFile === ".." || targetFile.startsWith("../")) {
        failures.push(`${where(link.line)}: 链接 ${link.target} 指到仓库外`);
        continue;
      }
    }
    const targetAbs = absPath(root, targetFile);
    if (!existsSync(targetAbs)) {
      failures.push(`${where(link.line)}: 链接 ${link.target} 指向不存在的文件（解析为 ${targetFile}）`);
      continue;
    }
    if (anchor !== null && anchor !== "" && targetFile.endsWith(".md") && isFile(targetAbs)) {
      const anchors = slugsOf(scanMarkdown(readText(targetAbs)).headings);
      if (!anchors.has(anchor)) {
        const known = [...anchors].slice(0, 6).join("、");
        failures.push(
          `${where(link.line)}: 锚点 #${anchor} 在 ${targetFile} 里没有对应的标题（现有：${known || "无"}）`,
        );
        continue;
      }
    }
    // 链到没登记译本的文档（中文原文）：要加 (Chinese) 的注记。
    if (
      targetFile.endsWith(".md") &&
      !registry.translations.has(targetFile) &&
      !registry.sources.has(targetFile)
    ) {
      const after = link.after;
      if (!/^\s*\(Chinese\)/.test(after)) {
        failures.push(
          `${where(link.line)}: 链到未翻译的 ${targetFile} 要在链接后加注 (Chinese)，例如 [x](${link.target}) (Chinese)`,
        );
      }
    }
  }
}

function checkRow(root, row, registry, failures, notes) {
  const sourceAbs = absPath(root, row.source);
  if (!isFile(sourceAbs)) {
    failures.push(`${TARGETS}:${row.line}: 源文件不存在：${row.source}`);
    return;
  }
  if (!isFile(absPath(root, row.translation))) {
    notes.push(`未翻译：${row.translation}（源 ${row.source}）`);
    return;
  }
  checkTranslation(root, row, registry, failures);
}

function runCheck(root, args) {
  if (args.length > 0) throw new UsageError(`check 不接受参数：${args.join(" ")}`);
  const { registry, errors } = readTargets(root);
  if (registry === null) return report(errors, []);
  const failures = [];
  const notes = [];
  for (const row of registry.rows) checkRow(root, row, registry, failures, notes);
  return report(errors.concat(failures), notes, registry.rows.length);
}

function report(failures, notes, registered = 0) {
  for (const note of notes) console.log(note);
  for (const failure of failures) console.log(failure);
  if (failures.length > 0) {
    console.log(
      `提示：上面 ${failures.length} 项要先修掉；头部里的 source-sha256 用 sha256sum 取前 12 位（macOS 用 shasum -a 256）`,
    );
    return 1;
  }
  console.log(`i18n check 通过：登记 ${registered} 个译本`);
  return 0;
}

function runStatus(root, args) {
  const strict = args.includes("--strict");
  const wanted = args.filter((arg) => arg !== "--strict");
  const flags = wanted.filter((arg) => arg.startsWith("--"));
  if (flags.length > 0) throw new UsageError(`status 不认识这些参数：${flags.join(" ")}`);
  const { registry, errors } = readTargets(root);
  if (registry === null) return report(errors, []);

  const problems = [];
  const unregistered = [];
  const rows = [];
  if (wanted.length === 0) {
    rows.push(...registry.rows);
  } else {
    for (const path of wanted) {
      const row = registry.rows.find((r) => r.translation === path || r.source === path);
      if (row === undefined) unregistered.push(`未登记：${path}（${TARGETS} 里没有这一对）`);
      else rows.push(row);
    }
  }

  let fresh = 0;
  let stale = 0;
  let noHeader = 0;
  let untranslated = 0;
  for (const row of rows) {
    const translationAbs = absPath(root, row.translation);
    if (!isFile(translationAbs)) {
      untranslated += 1;
      problems.push(`未翻译：${row.translation}（源 ${row.source}）`);
      continue;
    }
    if (!isFile(absPath(root, row.source))) {
      problems.push(`源文件不存在：${row.source}（${TARGETS}:${row.line}）`);
      continue;
    }
    const header = HEADER.exec(readText(translationAbs).split("\n", 1)[0].trim());
    if (!header) {
      noHeader += 1;
      problems.push(`缺头部：${row.translation}`);
      continue;
    }
    const recorded = header[1] === row.source ? header[2] : null;
    const current = sha256(readText(absPath(root, row.source))).slice(0, 12);
    if (recorded !== current) {
      stale += 1;
      const why = recorded === null ? `头部的 source=${header[1]} 与登记表不符` : `源 ${row.source} 已改`;
      problems.push(`过期：${row.translation}（${why}，记录于 ${header[3]}）`);
      problems.push(`  看改动：git diff ${header[3]} -- ${row.source}`);
      continue;
    }
    fresh += 1;
  }

  for (const line of unregistered) problems.push(line);
  for (const problem of problems) console.log(problem);
  console.log(`汇总：${stale} 过期，${noHeader} 缺头部，${untranslated} 未翻译，${fresh} 最新`);
  if (strict && problems.length > 0) {
    console.log(
      "提示：--strict 只放过最新的译本；未登记的路径先加进 " +
        `${TARGETS}，过期的把译本更新到源文件的最新内容（上面有 git diff 命令）`,
    );
    return 1;
  }
  return 0;
}

// ---- literal-diff ----

const STR = "\u0000STR";
const CHAR = "\u0000CHAR";

/**
 * Rust 源码 → 代码 token 序列：`{ text, line }[]`。注释丢掉；字符串（含 b"" / r#""# / c""）
 * 记成 STR，字符字面量记成 CHAR，生命周期 `'a` 原样保留。只为比较用，不追求完整的 Rust 词法。
 */
export function tokenize(src) {
  const c = src;
  const n = c.length;
  const out = [];
  let line = 1;
  let i = 0;
  const push = (text, at) => out.push({ text, line: at });
  const advance = (to) => {
    for (let k = i; k < to && k < n; k++) if (c[k] === "\n") line++;
    i = Math.min(to, n);
  };
  const quoted = (from) => {
    // from 指向开引号；返回闭引号之后的位置。
    let k = from + 1;
    while (k < n && c[k] !== '"') k += c[k] === "\\" ? 2 : 1;
    return k + 1;
  };
  const raw = (from) => {
    // from 指向 r 之后的第一个 # 或引号；返回结束位置，不是 raw 字符串时返回 -1。
    let k = from;
    while (k < n && c[k] === "#") k++;
    const hashes = k - from;
    if (c[k] !== '"') return -1;
    const close = '"' + "#".repeat(hashes);
    const end = c.indexOf(close, k + 1);
    return end < 0 ? n : end + close.length;
  };
  while (i < n) {
    const ch = c[i];
    const next = c[i + 1];
    if (/\s/.test(ch)) {
      advance(i + 1);
    } else if (ch === "/" && next === "/") {
      const end = c.indexOf("\n", i);
      advance(end < 0 ? n : end);
    } else if (ch === "/" && next === "*") {
      let depth = 0;
      let k = i;
      while (k < n) {
        if (c[k] === "/" && c[k + 1] === "*") {
          depth++;
          k += 2;
        } else if (c[k] === "*" && c[k + 1] === "/") {
          depth--;
          k += 2;
          if (depth === 0) break;
        } else k++;
      }
      advance(k);
    } else if (ch === '"') {
      push(STR, line);
      advance(quoted(i));
    } else if (/[A-Za-z_]/.test(ch)) {
      let k = i;
      while (k < n && /[A-Za-z0-9_]/.test(c[k])) k++;
      const word = c.slice(i, k);
      if (["b", "c"].includes(word) && c[k] === '"') {
        push(STR, line);
        advance(quoted(k));
      } else if (["r", "br", "cr"].includes(word) && (c[k] === '"' || c[k] === "#")) {
        const end = raw(k);
        if (end >= 0) {
          push(STR, line);
          advance(end);
        } else {
          push(word, line); // r#ident
          advance(k);
        }
      } else if (word === "b" && c[k] === "'") {
        const end = charEnd(c, k);
        push(CHAR, line);
        advance(end);
      } else {
        push(word, line);
        advance(k);
      }
    } else if (ch === "'") {
      const end = charEnd(c, i);
      if (end > 0) {
        push(CHAR, line);
        advance(end);
      } else {
        let k = i + 1;
        while (k < n && /[A-Za-z0-9_]/.test(c[k])) k++;
        push(c.slice(i, k), line);
        advance(k);
      }
    } else if (/[0-9]/.test(ch)) {
      let k = i;
      while (k < n && /[A-Za-z0-9_.]/.test(c[k]) && !(c[k] === "." && c[k + 1] === ".")) k++;
      push(c.slice(i, k), line);
      advance(k);
    } else {
      push(ch, line);
      advance(i + 1);
    }
  }
  return normalize(out);
}

/** from 指向 `'`：是字符字面量就返回结束位置，是生命周期 / 标签就返回 -1。 */
function charEnd(c, from) {
  if (c[from + 1] === "\\") {
    const end = c.indexOf("'", from + 3);
    return end < 0 ? -1 : end + 1;
  }
  const cp = c.codePointAt(from + 1);
  if (cp === undefined) return -1;
  const width = cp > 0xffff ? 2 : 1;
  return c[from + 1 + width] === "'" ? from + 2 + width : -1;
}

/**
 * 抹平 rustfmt 因字面量变长 / 变短而做的改写：match 分支体 `=> { expr }` 与 `=> expr,` 视为相同，
 * 闭合括号前的尾逗号去掉。
 */
function normalize(tokens) {
  const out = [];
  for (let i = 0; i < tokens.length; i++) {
    const t = tokens[i];
    // 标点逐字成 token，`=>` 是 `=` 加 `>`。
    if (t.text === "{" && out.at(-2)?.text === "=" && out.at(-1)?.text === ">") {
      const close = matching(tokens, i);
      const inner = tokens.slice(i + 1, close);
      if (close > 0 && inner.length > 0 && !topLevelSemicolon(inner)) {
        out.push(...normalize(inner));
        out.push({ text: ",", line: tokens[close].line });
        i = close;
        if (tokens[i + 1]?.text === ",") i++;
        continue;
      }
    }
    out.push(t);
  }
  return out.filter(
    (t, i) => !(t.text === "," && [")", "]", "}"].includes(out[i + 1]?.text)),
  );
}

function matching(tokens, open) {
  let depth = 0;
  for (let k = open; k < tokens.length; k++) {
    if (["(", "[", "{"].includes(tokens[k].text)) depth++;
    else if ([")", "]", "}"].includes(tokens[k].text) && --depth === 0) return k;
  }
  return -1;
}

function topLevelSemicolon(tokens) {
  let depth = 0;
  for (const t of tokens) {
    if (["(", "[", "{"].includes(t.text)) depth++;
    else if ([")", "]", "}"].includes(t.text)) depth--;
    else if (t.text === ";" && depth === 0) return true;
  }
  return false;
}

const show = (t) => (t.text === STR ? '"…"' : t.text === CHAR ? "'…'" : t.text);

/**
 * 两版源码遮掉字面量后的差异：没有差异返回 null，否则返回去掉公共前后缀后剩下的那一段
 * `{ oldLines: [a, b], newLines: [a, b], old: "…", new: "…" }`。
 */
export function codeDiff(oldSrc, newSrc) {
  const a = tokenize(oldSrc);
  const b = tokenize(newSrc);
  let head = 0;
  while (head < a.length && head < b.length && a[head].text === b[head].text) head++;
  if (head === a.length && head === b.length) return null;
  let tail = 0;
  while (
    tail < a.length - head &&
    tail < b.length - head &&
    a[a.length - 1 - tail].text === b[b.length - 1 - tail].text
  )
    tail++;
  const pa = a.slice(head, a.length - tail);
  const pb = b.slice(head, b.length - tail);
  const lines = (part, all) => {
    if (part.length > 0) return [part[0].line, part[part.length - 1].line];
    const at = all[head]?.line ?? all[all.length - 1]?.line ?? 1;
    return [at, at];
  };
  const clip = (part) => {
    const s = part.map(show).join(" ");
    return s.length > 200 ? `${s.slice(0, 200)} …` : s;
  };
  return { oldLines: lines(pa, a), newLines: lines(pb, b), old: clip(pa), new: clip(pb) };
}

function git(root, args) {
  return execFileSync("git", args, { cwd: root, encoding: "utf8", maxBuffer: 64 << 20 });
}

const isTest = (p) => p.startsWith("tests/") || p.endsWith("/tests.rs");

/** 相对 base 的 .rs 改动：`{ status, oldPath, newPath }[]`，含工作区未提交和未跟踪的文件。 */
function changedRustFiles(root, base) {
  const out = [];
  const fields = git(root, ["diff", "--name-status", "-z", "-M", base, "--", "*.rs"]).split("\0");
  for (let i = 0; i < fields.length - 1; ) {
    const status = fields[i++];
    if (status.startsWith("R") || status.startsWith("C")) {
      out.push({ status: status[0], oldPath: fields[i], newPath: fields[i + 1] });
      i += 2;
    } else {
      const p = fields[i++];
      out.push({ status: status[0], oldPath: p, newPath: p });
    }
  }
  for (const p of git(root, ["ls-files", "--others", "--exclude-standard", "-z", "--", "*.rs"])
    .split("\0")
    .filter(Boolean)) {
    out.push({ status: "A", oldPath: p, newPath: p });
  }
  return out;
}

function runLiteralDiff(root, args) {
  const includeTests = args.includes("--include-tests");
  const rest = args.filter((a) => a !== "--include-tests");
  if (rest.length !== 1) throw new UsageError("literal-diff 需要且只需要一个 <base>");
  const [base] = rest;
  try {
    git(root, ["rev-parse", "--verify", "--quiet", `${base}^{commit}`]);
  } catch {
    throw new UsageError(`base ${base} 不是一个提交（传分支名或提交号，例如 main）`);
  }
  const problems = [];
  for (const f of changedRustFiles(root, base)) {
    if (!includeTests && isTest(f.newPath) && isTest(f.oldPath)) continue;
    if (f.status === "A") {
      problems.push(`${f.newPath}: 新增文件`);
      continue;
    }
    if (f.status === "D") {
      problems.push(`${f.oldPath}: 删除文件`);
      continue;
    }
    const oldSrc = git(root, ["show", `${base}:${f.oldPath}`]);
    const full = `${root}/${f.newPath}`;
    const newSrc = existsSync(full) ? readFileSync(full, "utf8") : "";
    const d = codeDiff(oldSrc, newSrc);
    const renamed = f.oldPath === f.newPath ? "" : `（由 ${f.oldPath} 改名）`;
    if (d) {
      problems.push(
        `${f.newPath}:${d.newLines[0]}-${d.newLines[1]}${renamed}: 代码有改动（base 第 ${d.oldLines[0]}-${d.oldLines[1]} 行）\n` +
          `  - ${d.old}\n  + ${d.new}`,
      );
    } else if (renamed) {
      problems.push(`${f.newPath}${renamed}: 文件改名`);
    }
  }
  if (problems.length === 0) return 0;
  console.log(problems.join("\n"));
  console.error(
    `i18n: ${problems.length} 个 .rs 文件除字面量和注释外还有改动\n` +
      "提示：翻译只改字符串字面量；语序要换时在字面量里用 {0} / {1} 或具名参数，不动参数表；确有必要的代码改动在报告里逐条说明",
  );
  return 1;
}

function parseArgs(args) {
  let root = REPO_ROOT;
  const rest = [];
  for (let i = 0; i < args.length; i += 1) {
    const arg = args[i];
    if (arg === "--root") {
      if (args[i + 1] === undefined) throw new UsageError("--root 需要一个目录");
      root = resolve(args[(i += 1)]);
    } else if (arg.startsWith("--root=")) {
      root = resolve(arg.slice("--root=".length));
    } else {
      rest.push(arg);
    }
  }
  if (!existsSync(root)) throw new UsageError(`仓库根不存在：${root}`);
  return { root, rest };
}

function main(argv) {
  const [command, ...args] = argv;
  try {
    const { root, rest } = parseArgs(args);
    if (command === "check") return runCheck(root, rest);
    if (command === "status") return runStatus(root, rest);
    if (command === "literal-diff") return runLiteralDiff(root, rest);
    console.log(USAGE);
    return 2;
  } catch (error) {
    if (error instanceof UsageError) {
      console.error(`i18n: ${error.message}`);
      console.error(USAGE);
      return 2;
    }
    console.error(`i18n: ${error.message}`);
    return 2;
  }
}

// 被 scripts/i18n.test.mjs 导入时不执行。
if (process.argv[1] === fileURLToPath(import.meta.url)) {
  process.exitCode = main(process.argv.slice(2));
}
