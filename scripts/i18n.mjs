#!/usr/bin/env node
// 对外文档译本的检查与状态：中文是源，英文译本在 docs/en/（流程见 docs/i18n/README.md）。
//
//   node scripts/i18n.mjs check [--root <仓库根>]                          结构与链接，失败 exit 1
//   node scripts/i18n.mjs status [--strict [<译本>…]] [--root <仓库根>]    列出过期的译本与词典译文
//   node scripts/i18n.mjs literal-diff <base> [--include-tests] [--root <仓库根>]
//                                                   Rust 翻译只改字面量的守门检查，有代码改动 exit 1
//   node scripts/i18n.mjs export --lang en [--area <区域>] [--stale]       导出给译员的 JSONL
//   node scripts/i18n.mjs import <文件.jsonl>                              写回词典（先校验占位符），再跑 check
//   node scripts/i18n.mjs stamp [--lang en] [--area <区域>]                记录中文源哈希到 en.lock.json
//
// check 只判结构：头部、源文件存在、相对链接与锚点能解析、代码块与标题数同源文件一致；
// 代码块正文逐字同源文件，除非译本里上一行紧挨着 <!-- i18n: translated-code -->（用法见
// docs/i18n/README.md）。
// 源文件改了算「过期」，由 status 报告，不阻塞提交；只有 README.md 的过期卡发布
// （make i18n-release-check）。--root 给演示和临时样例用，默认是仓库根。
//
// literal-diff 把相对 <base> 改动过的 .rs 文件（含未提交、未跟踪的）和 base 比较：遮掉字符串 /
// 字符字面量与注释、忽略空白和 rustfmt 因字面量长短而做的换行后，剩下的代码差异逐文件列出。
// 默认跳过 tests/ 与 */tests.rs。译员（PLAN i18n C1–C7）交付前跑，输出必须为空。

import { execFileSync } from "node:child_process";
import { createHash } from "node:crypto";
import { existsSync, readdirSync, readFileSync, statSync, writeFileSync } from "node:fs";
import { dirname, join, posix, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { HAN_PATTERN, maskCode, maskComments } from "./i18n-scan.mjs";

const REPO_ROOT = resolve(dirname(fileURLToPath(import.meta.url)), "..");
const TARGETS = "docs/i18n/targets.txt";
const HEADER = /^<!-- i18n: source=(\S+) source-sha256=([0-9a-f]{12}) source-commit=([0-9a-f]{7,40}) -->$/;
const TRANSLATED_CODE = "<!-- i18n: translated-code -->";
const LINK = /!?\[([^\]]*)\]\(([^)\s]+)\)/g;
const USAGE = [
  "用法：",
  "  node scripts/i18n.mjs check [--root <仓库根>]",
  "  node scripts/i18n.mjs status [--strict [<译本>…]] [--root <仓库根>]",
  "  node scripts/i18n.mjs literal-diff <base> [--include-tests] [--root <仓库根>]",
  "  node scripts/i18n.mjs export --lang en [--area <区域>] [--stale] [--root <仓库根>]",
  "  node scripts/i18n.mjs import <文件.jsonl> [--root <仓库根>]",
  "  node scripts/i18n.mjs stamp [--lang en] [--area <区域>] [--root <仓库根>]",
  "",
  "check 同时检查前端词典与棘轮（web/src/i18n/、scripts/i18n-scan.mjs）。",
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
  const markers = [];
  let open = null;
  const lines = text.split("\n");
  lines.forEach((line, index) => {
    const fence = /^(`{3,}|~{3,})(.*)$/.exec(line.trimStart());
    if (fence) {
      if (open === null) {
        // 标记必须紧挨在起始行上一行（中间空一行就不算），见 checkTranslation。
        const above = index === 0 ? "" : lines[index - 1].trim();
        open = {
          marker: fence[1][0],
          info: fence[2].trim(),
          body: [],
          line: index + 1,
          translated: above === TRANSLATED_CODE,
        };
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
    if (line.trim() === TRANSLATED_CODE) markers.push({ line: index + 1 });
    const heading = /^(#{1,6})\s+(.*)$/.exec(line);
    if (heading) headings.push({ level: heading[1].length, text: heading[2].trim(), line: index + 1 });
    for (const match of line.matchAll(LINK)) {
      // 链接后面的文字也在这一行，切片只在行内做（行首偏移不等于全文偏移）。
      const end = match.index + match[0].length;
      links.push({ target: match[2], line: index + 1, after: line.slice(end, end + 12) });
    }
  });
  return { headings, fences, links, markers };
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

  // 代码块：起始行与正文都与源文件逐字相同；译本里上一行紧挨着
  // `<!-- i18n: translated-code -->` 的块只比起始行与块数，正文允许是英文。
  // 标记只在译本里有效：源文件里出现就失败，免得源文件的代码块被误认为可以译。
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
      if (actual.translated) return;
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

  // 代码块的翻译标记：只能在译本里、只能紧挨着代码块起始行，否则没任何作用。
  for (const marker of source.markers) {
    failures.push(
      `${row.source}:${marker.line}: ${TRANSLATED_CODE} 只在译本里有效，源文件要删掉`,
    );
  }
  const fenceStarts = new Set(translation.fences.map((fence) => fence.line));
  const unusedMarkers = translation.markers.filter((marker) => !fenceStarts.has(marker.line + 1));
  for (const marker of unusedMarkers) {
    failures.push(
      `${where(marker.line)}: ${TRANSLATED_CODE} 必须紧挨在代码块起始行的上一行（中间不能有空行）`,
    );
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

  if (wanted.length === 0) {
    const dictionary = dictionaryStatus(root);
    for (const line of dictionary.lines) console.log(line);
    problems.push(...dictionary.problems);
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

/** 源语言：中文。英文只是译本。 */
const SOURCE_LANG = "zh-CN";
const LANGS = [SOURCE_LANG, "en"];

/**
 * 词典目录与区域。`areas` 里每个名字对应 `<dir>/<lang>/<区域>.json`，key 必须带 `<区域>.` 前缀。
 * 桌面选择页整页一个区域（chooser），托盘菜单单独一个（tray，选择页经 set_tray_texts 交给外壳）。
 */
const DICTS = [
  {
    dir: "web/src/i18n",
    areas: ["common", "dialogs", "docs", "flow", "memory", "shell", "staff"],
  },
  {
    dir: "desktop/ui/src/i18n",
    areas: ["chooser", "tray"],
  },
];

/** 棘轮扫描的前端源码目录。 */
const RATCHET_DIRS = ["web/src", "desktop/ui/src"];

/** 棘轮只扫这些后缀。 */
const SOURCE_EXTENSIONS = [".js", ".jsx", ".ts", ".tsx"];
const TEST_FILE = /\.test\.(?:js|jsx|ts|tsx)$/;

/** 托盘菜单项的长度上限，和 `desktop` 侧 `set_tray_texts` 的校验一致（proposal §3.3.1）。 */
const TRAY_MAX_CHARS = 40;

/** `web/index.html` 里不写死 lang：语言由 `main.tsx` 启动时设置（proposal §3.3）。 */
const INDEX_HTML = "web/index.html";

/**
 * 棘轮的待清空表：文件 → 谁清（proposal §5.1 §5.2 的分工）。
 * 表里的文件必须**仍然**含汉字字面量；清完了就要把这一行删掉，否则本工具报错。
 */
const PENDING = new Map([
]);

/** 无参 `toLocale*()` 的待修点：它会跟系统语言走，跟界面语言不一致。 */
const PENDING_TO_LOCALE = new Map([]);

// ── check ──────────────────────────────────────────────────────────────

/** 前端词典与棘轮的全部问题；`runWebCheck` 与单测都走这里。 */
export function webProblems(root) {
  const problems = [];
  const stats = checkDictionaries(root, problems);
  checkRatchet(root, problems);
  checkIndexHtml(root, problems);
  return { problems, stats };
}

function runWebCheck(root) {
  const { problems, stats } = webProblems(root);

  if (problems.length > 0) {
    for (const problem of problems) console.error(`  - ${problem}`);
    console.error(`i18n check（前端）：${problems.length} 个问题`);
    return 1;
  }
  console.log(
    `i18n check（前端）：词典 ${stats.keys} 个 key × ${LANGS.length} 种语言；` +
      `棘轮待清 ${PENDING.size} 个文件、无参 toLocale* ${PENDING_TO_LOCALE.size} 处`,
  );
  return 0;
}

// ── 词典 ───────────────────────────────────────────────────────────────

function checkDictionaries(root, problems) {
  /** `${dir}|${lang}` → { key: value } */
  const merged = new Map();
  /** `${lang}|${key}` → 占位符名字数组，用来比对各语言 */
  const placeholders = new Map();

  for (const dict of DICTS) {
    const expected = dict.areas.map((area) => `${area}.json`);
    for (const lang of LANGS) {
      const dir = `${dict.dir}/${lang}`;
      const names = listFiles(root, dir)
        .filter((path) => path.endsWith(".json"))
        .map((path) => path.slice(dir.length + 1));
      for (const name of expected) {
        if (!names.includes(name)) problems.push(`${dir}/${name}：缺这个区域的词典`);
      }
      for (const name of names) {
        if (!expected.includes(name)) {
          problems.push(`${dir}/${name}：区域不在 DICTS 名单里（scripts/i18n.mjs）`);
        }
      }

      const area = new Map();
      for (const name of expected) {
        if (!names.includes(name)) continue;
        const path = `${dir}/${name}`;
        const areaName = name.replace(/\.json$/, "");
        for (const [key, value] of readDictionary(root, path, problems).entries()) {
          if (!key.startsWith(`${areaName}.`)) {
            problems.push(`${path}：key ${key} 的区域前缀应该是 ${areaName}.`);
          }
          const texts = textsOf(value, `${path}：${key}`, problems);
          placeholders.set(`${lang}|${key}`, placeholderNames(texts, `${path}：${key}`, problems));
          area.set(key, value);
        }
      }
      merged.set(`${dict.dir}|${lang}`, area);
    }

    const source = merged.get(`${dict.dir}|${SOURCE_LANG}`) ?? new Map();
    for (const lang of LANGS) {
      if (lang === SOURCE_LANG) continue;
      const target = merged.get(`${dict.dir}|${lang}`) ?? new Map();
      for (const key of target.keys()) {
        if (!source.has(key)) {
          problems.push(`${dict.dir}/${lang}：key ${key} 在中文词典里没有（中文是源语言）`);
          continue;
        }
        // 中文是字符串、译文是复数对象（或反过来）时，`selectPlural` 的行为不一样，
        // 译员也没法从中文源看出该写单数还是复数：两种语言的形状必须一致。
        const sourceValue = source.get(key);
        const targetValue = target.get(key);
        if (isPlural(sourceValue) !== isPlural(targetValue)) {
          problems.push(
            `${dict.dir}/${lang}：key ${key} 的形状和中文不一致（中文是` +
              `${isPlural(sourceValue) ? "复数对象" : "字符串"}，${lang} 是` +
              `${isPlural(targetValue) ? "复数对象" : "字符串"}）；要写单复数就把中文也写成 {"other": "…"}`,
          );
        }
        const a = placeholders.get(`${SOURCE_LANG}|${key}`) ?? [];
        const b = placeholders.get(`${lang}|${key}`) ?? [];
        if (a.join(",") !== b.join(",")) {
          problems.push(
            `${dict.dir}/${lang}：key ${key} 的占位符和中文不一致（中文 ${a.join(",") || "无"}，${lang} ${b.join(",") || "无"}）`,
          );
        }
      }
    }

    checkTitles(dict.dir, merged, problems);
    checkTrayLengths(dict.dir, merged, problems);
    checkFractionPlurals(dict.dir, merged, problems);
    checkUsage(root, dict, source, problems);
    checkPluralArguments(root, dict, source, problems);
    checkLock(root, dict, source, problems);
  }

  return { keys: countKeys(merged) };
}

function readDictionary(root, path, problems) {
  const raw = readFileSync(absPath(root, path), "utf8");
  let parsed;
  try {
    parsed = JSON.parse(raw);
  } catch (error) {
    problems.push(`${path}：JSON 解析失败（${error.message}）`);
    return new Map();
  }
  if (parsed === null || typeof parsed !== "object" || Array.isArray(parsed)) {
    problems.push(`${path}：顶层必须是对象`);
    return new Map();
  }
  if (raw !== canonicalJson(parsed)) {
    problems.push(`${path}：格式要按 key 排序、2 空格缩进、一行一条、文件末尾一个换行`);
  }
  return new Map(Object.entries(parsed).sort(([a], [b]) => (a < b ? -1 : a > b ? 1 : 0)));
}

function canonicalJson(value) {
  return `${JSON.stringify(value, null, 2)}\n`;
}

/** 值的所有文案（普通字符串一条，复数对象每条形式一条），顺便校验形状。 */
function textsOf(value, where, problems) {
  if (typeof value === "string") {
    if (value.trim() === "") problems.push(`${where}：值是空的`);
    return [value];
  }
  if (value === null || typeof value !== "object" || Array.isArray(value)) {
    problems.push(`${where}：值只能是字符串或复数对象 {"one": "…", "other": "…"}`);
    return [];
  }
  const forms = Object.keys(value);
  for (const form of forms) {
    if (form !== "one" && form !== "other") problems.push(`${where}：复数只认 one / other，不认识 ${form}`);
  }
  if (typeof value.other !== "string") problems.push(`${where}：复数必须有 other（中文只写 other）`);
  const texts = [];
  for (const [form, text] of Object.entries(value)) {
    if (typeof text !== "string") {
      problems.push(`${where}：复数 ${form} 的值不是字符串`);
      continue;
    }
    if (text.trim() === "") problems.push(`${where}：复数 ${form} 的值是空的`);
    texts.push(text);
  }
  return texts;
}

const PLACEHOLDER = /\{([A-Za-z_][A-Za-z0-9_]*)\}/g;

function placeholderNames(texts, where, problems) {
  const names = new Set();
  for (const text of texts) {
    const rest = text.replace(PLACEHOLDER, (whole, name) => {
      names.add(name);
      return "";
    });
    if (rest.includes("{") || rest.includes("}")) {
      problems.push(`${where}：文案里有不是 {name} 形式的花括号：${text}`);
    }
  }
  return [...names].sort();
}

function checkTitles(dir, merged, problems) {
  const titles = LANGS.map((lang) => merged.get(`${dir}|${lang}`)?.get("shell.document_title")).filter(
    (value) => typeof value === "string",
  );
  if (new Set(titles).size !== titles.length) {
    problems.push(`${dir}：shell.document_title 各语言的值必须互不相同（托盘靠标题变化换语言）`);
  }
}

function checkTrayLengths(dir, merged, problems) {
  for (const lang of LANGS) {
    for (const [key, value] of merged.get(`${dir}|${lang}`) ?? new Map()) {
      if (!key.startsWith("tray.")) continue;
      for (const text of textsOf(value, `${dir}/${lang}：${key}`, problems)) {
        const chars = [...text].length;
        if (chars > TRAY_MAX_CHARS) {
          problems.push(`${dir}/${lang}：${key} 有 ${chars} 个字符，托盘菜单项最多 ${TRAY_MAX_CHARS} 个`);
        }
        // 与 desktop/src/tray.rs 的 validate（char::is_control）同口径：运行时会整表拒绝。
        if (/\p{Cc}/u.test(text)) {
          problems.push(`${dir}/${lang}：${key} 含控制字符，托盘菜单项不能有（外壳会拒绝整张托盘表）`);
        }
      }
    }
  }
}

/** key 必须有使用点：在 `web/src`、`desktop/ui/src` 里能找到 `"区域.key"` 字面量。 */
// ── 复数 ───────────────────────────────────────────────────────────────

/** 「已用量 / 上限 单位」的分数：`{n} / {maxEntries} entries`。 */
const FRACTION_PLURAL = /\{n\}\s*\/\s*\{/;

/** 值是不是复数对象（`{one?, other}`）；字符串是单数形式。 */
function isPlural(value) {
  return value !== null && typeof value === "object";
}

/** 形如 `t(` 的调用开头，用来区分「调用点」与「表里的字符串」。 */
const CALL_HEAD = /(?:\bt|\btr|\btranslate)\(\s*$/;

/** 源码里的 key 字面量（区域.key）。 */
const KEY_LITERAL = /["'`]([a-z][a-z0-9_]*\.[a-z0-9_]+)["'`]/g;

/** 从 `from` 起取到配对的右括号（含嵌套的括号与花括号）；参数里不会有带括号的字符串。 */
function callArguments(source, from) {
  let depth = 0;
  for (let index = from; index < source.length; index += 1) {
    const char = source[index];
    if (char === "(" || char === "{") depth += 1;
    else if (char === ")" || char === "}") {
      if (depth === 0) return source.slice(from, index);
      depth -= 1;
    }
  }
  return source.slice(from);
}

/**
 * 分数型复数（`{n} / {maxEntries} entries`）的单位修饰的是分母，不跟分子 `n` 变单复数：
 * 写了 `one` 时 n=1 会渲染成 `1 / 40 entry`（review-tw B2）。这类 key 只写 `other`。
 */
function checkFractionPlurals(dir, merged, problems) {
  for (const lang of LANGS) {
    for (const [key, value] of merged.get(`${dir}|${lang}`) ?? new Map()) {
      if (!isPlural(value) || value.one === undefined) continue;
      if (typeof value.other !== "string" || !FRACTION_PLURAL.test(value.other)) continue;
      problems.push(
        `${dir}/${lang}：key ${key} 是「{n} / 上限 单位」的分数，单位跟分母走，不能有 one` +
          `（n=1 时会渲染成 ${JSON.stringify(value.one)}）；删掉 one，只留 other`,
      );
    }
  }
}

/**
 * 复数对象的 key 在每个 `t("key", …)` 使用点都必须传 `n`：`selectPlural` 只认 `n`，
 * 传 `count` / `entries` 这类名字会静默降级成 `other`（review-w A8）。
 */
function checkPluralArguments(root, dict, source, problems) {
  const pluralKeys = new Set();
  for (const [key, value] of source.entries()) if (isPlural(value)) pluralKeys.add(key);
  if (pluralKeys.size === 0) return;

  for (const dir of RATCHET_DIRS) {
    for (const path of listFiles(root, dir)) {
      if (!isSource(path) || TEST_FILE.test(path)) continue;
      const code = readText(absPath(root, path));
      for (const match of code.matchAll(KEY_LITERAL)) {
        const key = match[1];
        if (!pluralKeys.has(key)) continue;
        // 不是调用点（例如 `Record<…, Key>` 表里的字符串）就看不出传了什么，跳过。
        if (!CALL_HEAD.test(code.slice(Math.max(0, match.index - 40), match.index))) continue;
        const args = callArguments(code, match.index + match[0].length);
        if (/\bn\s*:/.test(args)) continue;
        const line = code.slice(0, match.index).split("\n").length;
        problems.push(
          `${path}:${line}：key ${key} 是复数对象，使用点必须传 n` +
            `（${dict.dir}/${SOURCE_LANG} 里它是 {one, other}，selectPlural 按 n 选形式）`,
        );
      }
    }
  }
}

function checkUsage(root, dict, source, problems) {
  const haystack = usageText(root);
  for (const key of source.keys()) {
    if (!haystack.includes(`"${key}"`) && !haystack.includes(`'${key}'`) && !haystack.includes(`\`${key}\``)) {
      problems.push(`${dict.dir}/${SOURCE_LANG}：key ${key} 没有使用点（web/src、desktop/ui/src 里找不到字面量）`);
    }
  }
}

function usageText(root) {
  const parts = [];
  for (const dir of RATCHET_DIRS) {
    for (const path of listFiles(root, dir)) {
      if (!isSource(path)) continue;
      parts.push(readFileSync(absPath(root, path), "utf8"));
    }
  }
  return parts.join("\n");
}

function countKeys(merged) {
  let total = 0;
  for (const [id, area] of merged) {
    if (id.endsWith(`|${SOURCE_LANG}`)) total += area.size;
  }
  return total;
}

// ── 词典译文工具（export / import / stamp / status） ──────────────────

/** 只有英文是译本；中文是源，不用锁。 */
const TARGET_LANG = "en";

/** JSONL 里 `short` 的判定：按钮/标签/徽章类的 key，译文要短。 */
const SHORT_KEY = /(?:_btn|_tab|_badge|_label)$/;

const HASH_RE = /^[0-9a-f]{12}$/;

function findDictForArea(area) {
  return DICTS.find((dict) => dict.areas.includes(area)) ?? null;
}

function lockFile(dir) {
  return `${dir}/en.lock.json`;
}

function messageTexts(value) {
  return typeof value === "string"
    ? [value]
    : Object.values(value).filter((text) => typeof text === "string");
}

function placeholdersOf(value) {
  const names = new Set();
  for (const text of messageTexts(value)) {
    for (const match of text.matchAll(PLACEHOLDER)) names.add(match[1]);
  }
  return [...names].sort();
}

/** 中文源值的哈希：复数只取 one/other 两个形式，挑出与文件写法无关的规范串。 */
function sourceHash(value) {
  const canonical =
    typeof value === "string" ? JSON.stringify(value) : JSON.stringify({ one: value.one, other: value.other });
  return sha256(canonical).slice(0, 12);
}

/** 读一个词典目录下某个语言的全部区域；读不到就按用法错误报，不静默跳过。 */
function loadDict(root, dir, lang) {
  const dict = DICTS.find((entry) => entry.dir === dir);
  const problems = [];
  const out = new Map();
  for (const area of dict.areas) {
    const path = `${dir}/${lang}/${area}.json`;
    if (!isFile(absPath(root, path))) {
      problems.push(`${path}：缺这个文件`);
      continue;
    }
    for (const [key, value] of readDictionary(root, path, problems)) out.set(key, value);
  }
  if (problems.length > 0) throw new UsageError(problems.join("；"));
  return out;
}

/** en.lock.json：key → 翻译时的中文源哈希。不存在返回 null（status 当空表，check 报缺文件）。 */
function readLock(root, dir, problems = []) {
  const path = lockFile(dir);
  if (!isFile(absPath(root, path))) return null;
  const raw = readText(absPath(root, path));
  let parsed;
  try {
    parsed = JSON.parse(raw);
  } catch (error) {
    problems.push(`${path}：JSON 解析失败（${error.message}）`);
    return {};
  }
  if (parsed === null || typeof parsed !== "object" || Array.isArray(parsed)) {
    problems.push(`${path}：顶层必须是对象`);
    return {};
  }
  for (const [key, value] of Object.entries(parsed)) {
    if (typeof value !== "string" || !HASH_RE.test(value)) {
      problems.push(`${path}：${key} 的值要是 12 位十六进制哈希`);
    }
  }
  if (raw !== canonicalJson(parsed)) {
    problems.push(`${path}：格式要按 key 排序、2 空格缩进、一行一条、文件末尾一个换行`);
  }
  return parsed;
}

function checkLock(root, dict, source, problems) {
  const path = lockFile(dict.dir);
  const lock = readLock(root, dict.dir, problems);
  if (lock === null) {
    problems.push(`${path}：缺这个文件（跑 node scripts/i18n.mjs stamp 生成）`);
    return;
  }
  for (const key of Object.keys(lock)) {
    if (!source.has(key)) problems.push(`${path}：key ${key} 在中文词典里没有（中文是源语言）`);
  }
}

function writeJson(root, path, value) {
  const sorted = Object.fromEntries(
    Object.entries(value).sort(([a], [b]) => (a < b ? -1 : a > b ? 1 : 0)),
  );
  writeFileSync(absPath(root, path), canonicalJson(sorted));
  return Object.keys(sorted).length;
}

/**
 * key → 第一个使用点 `path:line`；没有使用点的 key 不在表里（`check` 会报它）。
 * 测试文件里的字面量一样会被扫到，但不该当翻译的落点（`where` 要给译员看真实界面位置）。
 */
function usageIndex(root) {
  const index = new Map();
  for (const dir of RATCHET_DIRS) {
    for (const path of listFiles(root, dir)) {
      if (!isSource(path) || TEST_FILE.test(path)) continue;
      readText(absPath(root, path))
        .split("\n")
        .forEach((line, number) => {
          for (const match of line.matchAll(KEY_LITERAL)) {
            if (!index.has(match[1])) index.set(match[1], `${path}:${number + 1}`);
          }
        });
    }
  }
  return index;
}

/** export / import / stamp 共用的参数：只认 en，`--area` 必须在 DICTS 名单里。 */
function parseTranslateArgs(args, { allowStale = false } = {}) {
  let lang = TARGET_LANG;
  let area = null;
  let stale = false;
  const rest = [];
  for (let i = 0; i < args.length; i += 1) {
    const arg = args[i];
    if (arg === "--lang") {
      if (args[i + 1] === undefined) throw new UsageError("--lang 需要一个语言名");
      lang = args[(i += 1)];
    } else if (arg.startsWith("--lang=")) {
      lang = arg.slice("--lang=".length);
    } else if (arg === "--area") {
      if (args[i + 1] === undefined) throw new UsageError("--area 需要一个区域名");
      area = args[(i += 1)];
    } else if (arg.startsWith("--area=")) {
      area = arg.slice("--area=".length);
    } else if (arg === "--stale") {
      if (!allowStale) throw new UsageError("--stale 只给 export 用");
      stale = true;
    } else {
      rest.push(arg);
    }
  }
  if (lang !== TARGET_LANG) throw new UsageError(`--lang 只支持 ${TARGET_LANG}（中文是源语言，不用翻译）`);
  if (area !== null && findDictForArea(area) === null) {
    throw new UsageError(`没有这个区域：${area}（有 ${DICTS.flatMap((dict) => dict.areas).join("、")}）`);
  }
  return { lang, area, stale, rest };
}

/** 导出给译员的 JSONL：一行一个 key，中文源、现有英文、占位符、是否复数、是否短文案、使用点。 */
function runExport(root, args) {
  const { area, stale, rest } = parseTranslateArgs(args, { allowStale: true });
  if (rest.length > 0) throw new UsageError(`export 不认识这些参数：${rest.join(" ")}`);
  const usage = usageIndex(root);
  const lines = [];
  for (const dict of area === null ? DICTS : [findDictForArea(area)]) {
    const zh = loadDict(root, dict.dir, SOURCE_LANG);
    const en = loadDict(root, dict.dir, TARGET_LANG);
    const lock = readLock(root, dict.dir) ?? {};
    for (const name of area === null ? dict.areas : [area]) {
      const keys = [...zh.keys()].filter((key) => key.startsWith(`${name}.`)).sort();
      for (const key of keys) {
        const zhValue = zh.get(key);
        const enValue = en.get(key);
        // --stale：只出「没翻」或「翻了但中文源改过 / 没有 stamp 记录」的条目。
        if (stale && enValue !== undefined && lock[key] === sourceHash(zhValue)) continue;
        lines.push(
          JSON.stringify({
            key,
            zh: zhValue,
            en: enValue ?? null,
            placeholders: placeholdersOf(zhValue),
            plural: typeof zhValue !== "string",
            short: SHORT_KEY.test(key),
            where: usage.get(key) ?? "",
          }),
        );
      }
    }
  }
  process.stdout.write(lines.length === 0 ? "" : `${lines.join("\n")}\n`);
  return 0;
}

/** 英文值与中文源是否匹配：形状、非空、占位符集合。返回 null 表示通过。 */
function checkTranslatedValue(zhValue, enValue) {
  const mismatch = () => {
    const a = placeholdersOf(zhValue);
    const b = placeholdersOf(enValue);
    return `占位符和中文不一致（中文 ${a.join(",") || "无"}，英文 ${b.join(",") || "无"}）`;
  };
  if (typeof zhValue === "string") {
    if (typeof enValue !== "string") return "中文是普通文案，英文也要是字符串";
    if (enValue.trim() === "") return "英文是空的";
    return placeholdersOf(zhValue).join(",") === placeholdersOf(enValue).join(",") ? null : mismatch();
  }
  if (enValue === null || typeof enValue !== "object" || Array.isArray(enValue)) {
    return '中文是复数对象，英文也要是 {"one": "…", "other": "…"}';
  }
  for (const form of Object.keys(enValue)) {
    if (form !== "one" && form !== "other") return `复数只认 one / other，不认识 ${form}`;
  }
  if (typeof enValue.other !== "string") return "复数必须有 other";
  if (messageTexts(enValue).some((text) => text.trim() === "")) return "英文里有空值";
  return placeholdersOf(zhValue).join(",") === placeholdersOf(enValue).join(",") ? null : mismatch();
}

function findSourceKey(sources, key) {
  for (const [dir, source] of sources) {
    if (source.has(key)) return { dir, value: source.get(key) };
  }
  return null;
}

/** 写回词典：先整体校验（不改一个字），再按区域合并，最后跑一遍 check。 */
function runImport(root, args) {
  if (args.length !== 1) throw new UsageError("import 需要且只需要一个 JSONL 文件（export 的输出）");
  const file = resolve(args[0]);
  if (!isFile(file)) throw new UsageError(`文件不存在：${args[0]}`);
  const sources = new Map();
  for (const dict of DICTS) sources.set(dict.dir, loadDict(root, dict.dir, SOURCE_LANG));

  const problems = [];
  const groups = new Map();
  readText(file)
    .split("\n")
    .forEach((line, index) => {
      const text = line.trim();
      if (text === "") return;
      const at = `${args[0]}:${index + 1}`;
      let record;
      try {
        record = JSON.parse(text);
      } catch (error) {
        problems.push(`${at}: JSON 解析失败（${error.message}）`);
        return;
      }
      if (record === null || typeof record !== "object" || Array.isArray(record)) {
        problems.push(`${at}: 每行是一个 JSON 对象`);
        return;
      }
      if (typeof record.key !== "string") {
        problems.push(`${at}: 缺 key`);
        return;
      }
      const hit = findSourceKey(sources, record.key);
      if (hit === null) {
        problems.push(`${at}: ${record.key} 不在中文词典里`);
        return;
      }
      if (record.zh !== undefined && JSON.stringify(record.zh) !== JSON.stringify(hit.value)) {
        problems.push(`${at}: ${record.key} 的中文源在 export 之后改过，重新 export 再翻`);
        return;
      }
      // en 为 null：还没翻，跳过（不要把空值写进词典）。
      if (record.en === null || record.en === undefined) return;
      const verdict = checkTranslatedValue(hit.value, record.en);
      if (verdict !== null) {
        problems.push(`${at}: ${record.key}: ${verdict}`);
        return;
      }
      const area = record.key.slice(0, record.key.indexOf("."));
      const id = `${hit.dir}|${area}`;
      if (!groups.has(id)) groups.set(id, new Map());
      groups.get(id).set(record.key, record.en);
    });

  if (problems.length > 0) {
    for (const problem of problems) console.error(`  - ${problem}`);
    console.error(`i18n import：${problems.length} 处要改，什么都没写`);
    return 1;
  }

  for (const [id, values] of groups) {
    const [dir, area] = id.split("|");
    const path = `${dir}/${TARGET_LANG}/${area}.json`;
    const current = JSON.parse(readText(absPath(root, path)));
    for (const [key, value] of values) current[key] = value;
    const count = writeJson(root, path, current);
    console.log(`i18n: 写入 ${path}（${values.size} 条，共 ${count} 条英文）`);
  }

  const web = runWebCheck(root);
  const documents = runCheck(root, []);
  return web === 0 && documents === 0 ? 0 : 1;
}

/** 记录「翻译时的中文源哈希」：只给已经有英文的 key 上锁。 */
function runStamp(root, args) {
  const { area, rest } = parseTranslateArgs(args);
  if (rest.length > 0) throw new UsageError(`stamp 不认识这些参数：${rest.join(" ")}`);
  for (const dict of area === null ? DICTS : [findDictForArea(area)]) {
    const zh = loadDict(root, dict.dir, SOURCE_LANG);
    const en = loadDict(root, dict.dir, TARGET_LANG);
    const lock = readLock(root, dict.dir) ?? {};
    const next = {};
    for (const [key, hash] of Object.entries(lock)) {
      if (!zh.has(key)) continue;
      if (area !== null && key.startsWith(`${area}.`)) continue;
      next[key] = hash;
    }
    for (const key of zh.keys()) {
      if (area !== null && !key.startsWith(`${area}.`)) continue;
      if (!en.has(key)) continue;
      next[key] = sourceHash(zh.get(key));
    }
    const count = writeJson(root, lockFile(dict.dir), next);
    console.log(`i18n: 写入 ${lockFile(dict.dir)}（${count} 个 key）`);
  }
  return 0;
}

/** status 的词典部分：过期 = lock 有记录但哈希不符；未审 = 有英文但没 lock 记录。 */
function dictionaryStatus(root) {
  const lines = [];
  const problems = [];
  for (const dict of DICTS) {
    const zh = loadDict(root, dict.dir, SOURCE_LANG);
    const en = loadDict(root, dict.dir, TARGET_LANG);
    const lock = readLock(root, dict.dir, problems) ?? {};
    let fresh = 0;
    let stale = 0;
    let unreviewed = 0;
    let missing = 0;
    for (const key of zh.keys()) {
      if (!en.has(key)) {
        missing += 1;
        continue;
      }
      if (lock[key] === undefined) {
        unreviewed += 1;
        problems.push(`未审：${key}（有英文但没有 stamp 记录；确认译文后跑 node scripts/i18n.mjs stamp）`);
        continue;
      }
      if (lock[key] !== sourceHash(zh.get(key))) {
        stale += 1;
        const area = key.slice(0, key.indexOf("."));
        problems.push(
          `过期：${key}（中文源在翻译后改过；node scripts/i18n.mjs export --lang en --area ${area} --stale 重新导出）`,
        );
        continue;
      }
      fresh += 1;
    }
    lines.push(
      `词典 ${dict.dir}：${en.size} 条已译（${fresh} 最新，${stale} 过期，${unreviewed} 未审），${missing} 条未翻译`,
    );
  }
  return { lines, problems };
}

// ── 棘轮 ───────────────────────────────────────────────────────────────

function checkRatchet(root, problems) {
  const files = ratchetFiles(root);
  const pending = new Map(PENDING);
  const pendingToLocale = new Map(PENDING_TO_LOCALE);

  for (const [path, owner] of PENDING.entries()) {
    if (!files.includes(path)) problems.push(`${path}：PENDING 里的文件不存在了（${owner}），请删掉这一行`);
  }
  for (const [path, owner] of PENDING_TO_LOCALE.entries()) {
    if (!files.includes(path)) problems.push(`${path}：toLocale 待修表里的文件不存在了（${owner}），请删掉这一行`);
  }

  for (const path of files) {
    const source = readFileSync(absPath(root, path), "utf8");
    const han = hanLines(maskComments(source));
    const owner = pending.get(path);
    if (owner === undefined) {
      if (han.length > 0) {
        const hint = han.slice(0, 3).join("、");
        const more = han.length > 3 ? ` 等共 ${han.length} 行` : "";
        problems.push(`${path}：还有汉字字面量（第 ${hint} 行${more}），抽到 ${dictDirFor(path)}/${SOURCE_LANG}/*.json`);
      }
    } else {
      pending.delete(path);
      if (han.length === 0) problems.push(`${path}：已经没有汉字字面量了，请从 PENDING 删掉这一行（${owner}）`);
    }

    const bare = noArgToLocaleLines(maskCode(source));
    const toLocaleOwner = pendingToLocale.get(path);
    if (toLocaleOwner === undefined) {
      if (bare.length > 0) {
        problems.push(`${path}：第 ${bare.join("、")} 行有没传参数的 toLocale*()，改用 i18n 的 fmtDateTime`);
      }
    } else {
      pendingToLocale.delete(path);
      if (bare.length === 0) {
        problems.push(`${path}：已经没有无参 toLocale*() 了，请从 toLocale 待修表删掉这一行（${toLocaleOwner}）`);
      }
    }
  }
}

/** 源文件该往哪份词典抽：和它同一个 `src/` 下的 `i18n/`（web 或桌面选择页）。 */
function dictDirFor(path) {
  const dict = DICTS.find((entry) => path.startsWith(entry.dir.replace(/i18n$/, "")));
  return (dict ?? DICTS[0]).dir;
}

function ratchetFiles(root) {
  const out = [];
  for (const dir of RATCHET_DIRS) {
    for (const path of listFiles(root, dir)) {
      if (path.includes("/i18n/") || !isSource(path)) continue;
      if (path.endsWith(".test.ts") || path.endsWith(".test.tsx")) continue;
      out.push(path);
    }
  }
  return out;
}

function hanLines(masked) {
  const lines = [];
  masked.split("\n").forEach((line, index) => {
    if (HAN_PATTERN.test(line)) lines.push(index + 1);
  });
  return lines;
}

const NO_ARG_TO_LOCALE = /\.toLocale[A-Za-z]*\s*\(\s*\)/;

function noArgToLocaleLines(code) {
  const lines = [];
  code.split("\n").forEach((line, index) => {
    if (NO_ARG_TO_LOCALE.test(line)) lines.push(index + 1);
  });
  return lines;
}

// ── 网页骨架 ───────────────────────────────────────────────────────────

function checkIndexHtml(root, problems) {
  let html;
  try {
    html = readFileSync(absPath(root, INDEX_HTML), "utf8");
  } catch {
    problems.push(`${INDEX_HTML}：读不到这个文件`);
    return;
  }
  if (/<html[^>]*\slang\s*=/i.test(html)) {
    problems.push(`${INDEX_HTML}：不要写死 lang，语言由 main.tsx 启动时设置（proposal §3.3）`);
  }
}

// ── 小工具 ─────────────────────────────────────────────────────────────

function isSource(path) {
  return SOURCE_EXTENSIONS.some((extension) => path.endsWith(extension));
}

/** 递归列出 `dir` 下的文件，返回相对仓库根的路径（`/` 分隔），按字典序。 */
function listFiles(root, dir) {
  const out = [];
  const walk = (rel) => {
    let entries;
    try {
      entries = readdirSync(absPath(root, rel), { withFileTypes: true });
    } catch {
      return;
    }
    for (const entry of entries) {
      const child = `${rel}/${entry.name}`;
      if (entry.isDirectory()) walk(child);
      else if (entry.isFile()) out.push(child);
    }
  };
  walk(dir);
  return out.sort();
}

function main(argv) {
  const [command, ...args] = argv;
  try {
    const { root, rest } = parseArgs(args);
    if (command === "check") {
      // --root 指向别处时（演示、临时样例）只查那个目录里的文档，前端总是查本仓库。
      const web = root === REPO_ROOT ? runWebCheck(root) : 0;
      const documents = runCheck(root, rest);
      return web === 0 && documents === 0 ? 0 : 1;
    }
    if (command === "status") return runStatus(root, rest);
    if (command === "literal-diff") return runLiteralDiff(root, rest);
    if (command === "export") return runExport(root, rest);
    if (command === "import") return runImport(root, rest);
    if (command === "stamp") return runStamp(root, rest);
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
