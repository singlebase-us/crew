#!/usr/bin/env node
// 对外文档译本的检查与状态：中文是源，英文译本在 docs/en/（流程见 docs/i18n/README.md）。
//
//   node scripts/i18n.mjs check [--root <仓库根>]                          结构与链接，失败 exit 1
//   node scripts/i18n.mjs status [--strict [<译本>…]] [--root <仓库根>]    列出过期的译本
//
// check 只判结构：头部、源文件存在、相对链接与锚点能解析、代码块与标题数同源文件一致。
// 源文件改了算「过期」，由 status 报告，不阻塞提交；只有 README.md 的过期卡发布
// （make i18n-release-check）。--root 给演示和临时样例用，默认是仓库根。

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

process.exitCode = main(process.argv.slice(2));
