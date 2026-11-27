// `parseSize`：服务端第一帧只用来报终端尺寸，坏数据要当没收到，不能把整页带崩。

import assert from "node:assert/strict";
import { test } from "node:test";
import { parseSize } from "./size.ts";

test("parseSize reads the size frame", () => {
  assert.deepEqual(parseSize('{"cols":80,"rows":24}'), { cols: 80, rows: 24 });
});

test("parseSize ignores anything that is not a size", () => {
  for (const text of ["", "$ hello", "{}", '{"cols":0,"rows":24}', '{"cols":"80","rows":24}', "[1,2]", "null"]) {
    assert.equal(parseSize(text), null, text);
  }
});
