import assert from "node:assert/strict";
import test from "node:test";

import { CWD_MAX_LENGTH, cwdFromOsc, cwdFromOsc633, cwdFromOsc7 } from "./osc.ts";

test("cwdFromOsc633 unescapes like VS Code", () => {
  assert.equal(cwdFromOsc633("P;Cwd=/w/repo"), "/w/repo");
  // `;` 报成 `\x3b`，反斜杠报成 `\\`（`__vsc_escape_value`）。
  assert.equal(cwdFromOsc633("P;Cwd=/w/od\\x3bd"), "/w/od;d");
  assert.equal(cwdFromOsc633("P;Cwd=/w/back\\\\slash"), "/w/back\\slash");
  // 0x20 以下报成 `\xHH`。
  assert.equal(cwdFromOsc633("P;Cwd=/w/new\\x0aline"), null, "a newline is a control character, refuse it");
  // 不认识的转义原样保留，不丢路径。
  assert.equal(cwdFromOsc633("P;Cwd=/w/keep\\q"), "/w/keep\\q");
  // 结尾一个孤立的反斜杠。
  assert.equal(cwdFromOsc633("P;Cwd=/w/tail\\"), "/w/tail\\");
  // 不是 `P;Cwd=` 那一项：命令边界、别的属性。
  assert.equal(cwdFromOsc633("A"), null);
  assert.equal(cwdFromOsc633("P;IsWindows=1"), null);
  assert.equal(cwdFromOsc633("Cwd=/w/repo"), null);
});

test("cwdFromOsc7 keeps the path of file URLs and ignores the host", () => {
  assert.equal(cwdFromOsc7("file:///w/repo"), "/w/repo");
  // host 忽略：WSL / 远端机器报自己的 hostname 也一样。
  assert.equal(cwdFromOsc7("file://box/w/repo"), "/w/repo");
  // 百分号编码还原（空格、中文）。
  assert.equal(cwdFromOsc7("file:///w/my%20repo"), "/w/my repo");
  assert.equal(cwdFromOsc7("file:///w/%E4%B8%AD%E6%96%87"), "/w/中文");
  // 不是 file://、没有 path、还原失败。
  assert.equal(cwdFromOsc7("https://example.com/w"), null);
  assert.equal(cwdFromOsc7("file://host"), null);
  assert.equal(cwdFromOsc7("file:///w/%zz"), null);
  // `%1b`、`%0a` 还原出来是控制字符：当作没报（标题栏只显示）。
  assert.equal(cwdFromOsc7("file:///w/%1b[31mred"), null);
  assert.equal(cwdFromOsc7("file:///w/a%0ab"), null);
  assert.equal(cwdFromOsc7("file:///w/%7f"), null);
});

test("a directory that is too long to be a path is refused", () => {
  const long = "/" + "a".repeat(CWD_MAX_LENGTH);
  assert.equal(CWD_MAX_LENGTH, 4_096);
  assert.equal(cwdFromOsc633(`P;Cwd=${long}`), null);
  assert.equal(cwdFromOsc7(`file://${long}`), null);
  // 刚好到上限的照用（上限是「不超过」）。
  const atLimit = "/" + "a".repeat(CWD_MAX_LENGTH - 1);
  assert.equal(cwdFromOsc633(`P;Cwd=${atLimit}`), atLimit);
});

test("other OSC payloads give no directory", () => {
  // 别的 OSC 编号（标题 0 / 2、超链接 8、配色 10）都不是目录。
  assert.equal(cwdFromOsc(0, "title"), null);
  assert.equal(cwdFromOsc(2, "title"), null);
  assert.equal(cwdFromOsc(8, "id=1;https://example.com"), null);
  assert.equal(cwdFromOsc(10, "rgb:0000/0000/0000"), null);
  // 633 里不是报目录的项、7 里不是 file:// 的都不算。
  assert.equal(cwdFromOsc(633, "B"), null);
  assert.equal(cwdFromOsc(7, "http://example.com/w"), null);
  // 两条真序列各走各的解析。
  assert.equal(cwdFromOsc(633, "P;Cwd=/w/repo"), "/w/repo");
  assert.equal(cwdFromOsc(7, "file:///w/repo"), "/w/repo");
});
