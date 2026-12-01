// 终端尺寸的纯函数：坏数据要当没收到，量出来的行列不能越过服务端的范围。

import assert from "node:assert/strict";
import { test } from "node:test";
import { clampSize, HISTORY_LINES, MAX_HISTORY, parseSize, sameSize, sizeMessage, streamPath } from "./size.ts";

test("parseSize reads the size frame", () => {
  assert.deepEqual(parseSize('{"cols":80,"rows":24}'), { cols: 80, rows: 24 });
});

test("parseSize ignores anything that is not a size", () => {
  for (const text of ["", "$ hello", "{}", '{"cols":0,"rows":24}', '{"cols":"80","rows":24}', "[1,2]", "null"]) {
    assert.equal(parseSize(text), null, text);
  }
});

test("clampSize keeps a measured size and floors fractions", () => {
  assert.deepEqual(clampSize({ cols: 132, rows: 43 }), { cols: 132, rows: 43 });
  assert.deepEqual(clampSize({ cols: 132.9, rows: 43.2 }), { cols: 132, rows: 43 });
});

test("clampSize pulls a tiny or huge panel into the range the server accepts", () => {
  assert.deepEqual(clampSize({ cols: 2, rows: 1 }), { cols: 20, rows: 5 });
  assert.deepEqual(clampSize({ cols: 9000, rows: 4000 }), { cols: 500, rows: 300 });
  assert.deepEqual(clampSize({ cols: 20, rows: 300 }), { cols: 20, rows: 300 });
});

test("clampSize has no answer while the panel cannot be measured", () => {
  for (const proposed of [undefined, {}, { cols: 80 }, { cols: Number.NaN, rows: 24 }, { cols: 80, rows: Infinity }]) {
    assert.equal(clampSize(proposed), null, JSON.stringify(proposed));
  }
});

test("sameSize compares both numbers and never matches an unknown size", () => {
  assert.equal(sameSize({ cols: 80, rows: 24 }, { cols: 80, rows: 24 }), true);
  assert.equal(sameSize({ cols: 80, rows: 24 }, { cols: 80, rows: 25 }), false);
  assert.equal(sameSize(null, { cols: 80, rows: 24 }), false);
  assert.equal(sameSize(null, null), false);
});

test("sizeMessage is exactly the two keys the server accepts", () => {
  assert.equal(sizeMessage({ cols: 100, rows: 30 }), '{"cols":100,"rows":30}');
  const extra = { cols: 100, rows: 30, input: "ls\r" };
  assert.equal(sizeMessage(extra), '{"cols":100,"rows":30}');
});

test("streamPath carries the panel size and keeps a remote address whole", () => {
  assert.equal(streamPath("t1", { cols: 132, rows: 43 }), "/api/terminals/t1/ws?cols=132&rows=43&history=5000");
  assert.equal(
    streamPath("wsl/t67", { cols: 80, rows: 24 }),
    "/api/terminals/wsl/t67/ws?cols=80&rows=24&history=5000",
  );
});

test("every connection asks for the terminal's scrollback as history, which the server caps", () => {
  // 每次连接（首次、停放后恢复、断线重连）都走这一条路径，所以都带 `history`。
  assert.equal(HISTORY_LINES, MAX_HISTORY);
  assert.equal(streamPath("t1", { cols: 80, rows: 24 }, 0), "/api/terminals/t1/ws?cols=80&rows=24&history=0");
});
