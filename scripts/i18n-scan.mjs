// 源码扫描：把注释（可选地，连字面量内容）换成空格，保留偏移与换行。
// 只给 scripts/i18n.mjs 的棘轮用，不是通用解析器。
//
// 为什么自己写：仓库里的 typescript 是原生版（7.x），只导出 `version`，没有编译器 API，
// 拿不到 AST。棘轮只需要知道「哪些字符在注释里、哪些在字面量里」，一个小状态机够了。
//
// 已知边界（本仓库文字里都不出现；棘轮宁可少数一行，也不误报正常代码）：
// - JSX 文本里的 `//` 会被当成行注释，除非它前面是 `http:`、`https:` 这类协议头；
//   那样的话该行 `//` 之后的汉字扫不到。
// - 正则字面量靠前一个记号判断（`(`、`=`、`return` 这类），`if (x) /re/.test(y)` 这种写法
//   会被当成除号；正则里出现 `//` 或引号时可能判断错。

/** 前面是这些记号时，`/` 是正则字面量的开头，不是除号。 */
const REGEX_AFTER_KEYWORDS = new Set([
  "await",
  "case",
  "delete",
  "do",
  "else",
  "in",
  "instanceof",
  "new",
  "of",
  "return",
  "throw",
  "typeof",
  "void",
  "yield",
]);

const REGEX_AFTER_PUNCT = "([{,;:=!&|?+-*%~^<>";

/** `https://` 这类协议头，JSX 文本里出现时别把 `//` 当注释。 */
const URL_SCHEMES = new Set(["chrome", "data", "file", "ftp", "http", "https", "mailto", "tauri", "ws", "wss"]);

/** 汉字（基本区、扩展 A、兼容区）。 */
export const HAN_PATTERN = /[\u3400-\u4dbf\u4e00-\u9fff\uf900-\ufaff]/u;

/** 只把注释换成空格：字面量与 JSX 文本原样留着，用来找汉字。 */
export function maskComments(source) {
  return mask(source, false);
}

/**
 * 注释与字面量内容都换成空格，只剩代码骨架，用来找 `toLocale*()` 这类调用。
 * 模板字面量里 `${}` 包着的是代码，照样留着（`title={`${d.toLocaleString()}`}` 要能查到）。
 */
export function maskCode(source) {
  return mask(source, true);
}

function mask(source, hideLiterals) {
  const chars = source.split("");
  walk(source, chars, 0, hideLiterals, false);
  return chars.join("");
}

/** 扫一段代码。`insideInterpolation` 时遇到配平的 `}` 就返回（模板字面量的 `${}`）。 */
function walk(source, chars, start, hideLiterals, insideInterpolation) {
  const length = source.length;
  let prev = "";
  let depth = 0;
  let i = start;
  while (i < length) {
    const c = source[i];
    const next = source[i + 1];
    if (c === "/" && next === "/" && !looksLikeUrl(source, i)) {
      const newline = source.indexOf("\n", i);
      const stop = newline < 0 ? length : newline;
      blank(chars, i, stop);
      i = stop;
      continue;
    }
    if (c === "/" && next === "*") {
      const close = source.indexOf("*/", i + 2);
      const stop = close < 0 ? length : close + 2;
      blank(chars, i, stop);
      i = stop;
      continue;
    }
    if (c === "`") {
      i = walkTemplate(source, chars, i, hideLiterals);
      prev = "`";
      continue;
    }
    if (c === '"' || c === "'") {
      const stop = skipQuoted(source, i, c);
      if (hideLiterals) blank(chars, i + 1, stop - 1);
      prev = c;
      i = stop;
      continue;
    }
    if (c === "/" && regexAllowed(prev)) {
      const stop = skipRegex(source, i);
      if (hideLiterals) blank(chars, i + 1, stop - 1);
      prev = "/";
      i = stop;
      continue;
    }
    if (c === "{") {
      depth++;
      i++;
      prev = "{";
      continue;
    }
    if (c === "}") {
      if (depth === 0 && insideInterpolation) return i + 1;
      depth = Math.max(0, depth - 1);
      i++;
      prev = "}";
      continue;
    }
    if (/[A-Za-z0-9_$]/.test(c)) {
      let end = i + 1;
      while (end < length && /[A-Za-z0-9_$]/.test(source[end])) end++;
      prev = source.slice(i, end);
      i = end;
      continue;
    }
    if (!/\s/.test(c)) prev = c;
    i++;
  }
  return length;
}

/** 扫一个模板字面量：正文按需涂掉，`${}` 里的代码交给 `walk`。返回结尾反引号之后。 */
function walkTemplate(source, chars, i, hideLiterals) {
  let j = i + 1;
  while (j < source.length) {
    const c = source[j];
    if (c === "\\") {
      if (hideLiterals) blank(chars, j, j + 2);
      j += 2;
      continue;
    }
    if (c === "`") return j + 1;
    if (c === "$" && source[j + 1] === "{") {
      if (hideLiterals) blank(chars, j, j + 2);
      j = walk(source, chars, j + 2, hideLiterals, true);
      if (hideLiterals) blank(chars, j - 1, j);
      continue;
    }
    if (hideLiterals) blank(chars, j, j + 1);
    j++;
  }
  return j;
}

function blank(chars, from, to) {
  for (let k = Math.max(from, 0); k < to && k < chars.length; k++) {
    if (chars[k] !== "\n") chars[k] = " ";
  }
}

function looksLikeUrl(source, i) {
  if (source[i - 1] !== ":") return false;
  let start = i - 2;
  while (start >= 0 && /[A-Za-z0-9+.-]/.test(source[start])) start--;
  return URL_SCHEMES.has(source.slice(start + 1, i - 1).toLowerCase());
}

function regexAllowed(prev) {
  if (prev === "") return true;
  if (/^[A-Za-z_$][A-Za-z0-9_$]*$/.test(prev)) return REGEX_AFTER_KEYWORDS.has(prev);
  return prev.length === 1 && REGEX_AFTER_PUNCT.includes(prev);
}

function skipQuoted(source, i, quote) {
  let j = i + 1;
  while (j < source.length) {
    const c = source[j];
    if (c === "\\") {
      j += 2;
      continue;
    }
    if (c === quote) return j + 1;
    if (c === "\n") return j;
    j++;
  }
  return j;
}

function skipRegex(source, i) {
  let j = i + 1;
  let inClass = false;
  while (j < source.length) {
    const c = source[j];
    if (c === "\\") {
      j += 2;
      continue;
    }
    if (c === "\n") return j;
    if (inClass) {
      if (c === "]") inClass = false;
    } else if (c === "[") {
      inClass = true;
    } else if (c === "/") {
      return j + 1;
    }
    j++;
  }
  return j;
}
