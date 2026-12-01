// 拖拽载荷与落点：编解码只认自己的两种、边界情况下不炸；落点按最近的边定，平局有固定顺序。

import assert from "node:assert/strict";
import { test } from "node:test";
import { carries, decodeDrag, dragType, dropIndex, dropSide, encodeDrag, PANE_TYPE, ROW_TYPE, SHEET_TYPE } from "./drag.ts";

const BOX = { x: 100, y: 200, w: 400, h: 300 };

test("a row payload and a pane payload round-trip and pick their own drag type", () => {
  const row = { kind: "row", address: "t14m" } as const;
  const pane = { kind: "pane", sheetId: "s1", leafId: "p3" } as const;
  assert.deepEqual(decodeDrag(encodeDrag(row)), row);
  assert.deepEqual(decodeDrag(encodeDrag(pane)), pane);
  assert.equal(dragType(row), ROW_TYPE);
  assert.equal(dragType(pane), PANE_TYPE);
  assert.notEqual(ROW_TYPE, PANE_TYPE);
  assert.equal(SHEET_TYPE, "application/x-crew-sheet");
  assert.equal(carries([ROW_TYPE, "text/plain"], ROW_TYPE), true);
  assert.equal(carries(["text/plain"], ROW_TYPE), false);
});

test("garbage, unknown kinds and half-filled payloads decode to nothing instead of throwing", () => {
  assert.equal(decodeDrag(null), null);
  assert.equal(decodeDrag(""), null);
  assert.equal(decodeDrag("not json"), null);
  assert.equal(decodeDrag("[]"), null);
  assert.equal(decodeDrag('{"kind":"sheet","sheetId":"s1"}'), null);
  assert.equal(decodeDrag('{"kind":"row","address":""}'), null);
  assert.equal(decodeDrag('{"kind":"row"}'), null);
  assert.equal(decodeDrag('{"kind":"pane","sheetId":"s1"}'), null);
  assert.equal(decodeDrag('{"kind":"pane","sheetId":"s1","leafId":7}'), null);
});

test("the drop side is whichever edge of the pane is nearest, with a fixed order on ties", () => {
  // 右边缘：右边最近。
  assert.equal(dropSide(BOX, { x: 495, y: 350 }), "right");
  assert.equal(dropSide(BOX, { x: 120, y: 350 }), "left");
  assert.equal(dropSide(BOX, { x: 300, y: 210 }), "up");
  assert.equal(dropSide(BOX, { x: 300, y: 490 }), "down");
  // 正中点：这块是 400×300，上下两条边更近，所以拆上下。
  assert.equal(dropSide(BOX, { x: 300, y: 350 }), "up");
  // 正方形正中间四边一样近：按固定顺序定成「左」，同一个落点每次都拆同一边。
  assert.equal(dropSide({ x: 0, y: 0, w: 100, h: 100 }, { x: 50, y: 50 }), "left");
  // 落在框外也照样给一个方向（拖动时指针可能越过一格）。
  assert.equal(dropSide(BOX, { x: 900, y: 350 }), "right");
});

test("a tab dropped on another one lands on the slot the pointer is over, accounting for the gap it leaves", () => {
  // [A,B,C]：把 A 拖到 B 的右半边 → 停在第 1 位（B,A,C）。
  assert.equal(dropIndex(0, 1, true), 1);
  assert.equal(dropIndex(0, 1, false), 0);
  // A 拖到 C 的右半边 → 最后一位。
  assert.equal(dropIndex(0, 2, true), 2);
  // C 拖到 A 的左半边 → 第 0 位。
  assert.equal(dropIndex(2, 0, false), 0);
  assert.equal(dropIndex(2, 0, true), 1);
  // 落在自己身上：不动。
  assert.equal(dropIndex(1, 1, true), 1);
  assert.equal(dropIndex(1, 1, false), 1);
});
