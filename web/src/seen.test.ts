// 完成 / 空闲与「在看」（PLAN §4.8、§4.26）：显示规则、谁算在看、这一刻要写哪些已读。

import assert from "node:assert/strict";
import { test } from "node:test";
import { lookingAt, seenTurnOf, seenWrites, settleWritten, shownStatus } from "./seen.ts";
import type { Workspace } from "./workspace/model/sheets.ts";

test("shownStatus shows done until the turn is seen, then idle", () => {
  assert.equal(shownStatus("done", 3, 2), "done");
  assert.equal(shownStatus("idle", 3, 2), "done");
  assert.equal(shownStatus("done", 3, 3), "idle");
  assert.equal(shownStatus("idle", 0, 0), "idle");
  // 不认得的状态词同 idle / done（herdr 约定：其余的都按轮次判）。
  assert.equal(shownStatus("waiting", 2, 1), "done");
});

test("shownStatus keeps working, blocked and error whatever the seen turn", () => {
  for (const status of ["working", "blocked", "error"]) {
    assert.equal(shownStatus(status, 5, 0), status);
    assert.equal(shownStatus(status, 5, 5), status);
  }
});

test("shownStatus without a seen label keeps hc's word; a missing label is not 0", () => {
  assert.equal(shownStatus("done", 3, null), "done");
  assert.equal(shownStatus("idle", 3, undefined), "idle");
  assert.equal(shownStatus(null, 3, 0), null);
  assert.equal(shownStatus(undefined, 3, 0), undefined);
  // 旧 hc 没有 turn：按 0，看过一次（seen 0）就是空闲。
  assert.equal(shownStatus("done", undefined, 0), "idle");
});

test("seenTurnOf takes the larger of the label and what this page just wrote", () => {
  const written = new Map([["t1", 4]]);
  assert.equal(seenTurnOf({ address: "t1", seen_turn: 2 }, written), 4);
  assert.equal(seenTurnOf({ address: "t1", seen_turn: 6 }, written), 6);
  assert.equal(seenTurnOf({ address: "t1", seen_turn: null }, written), 4);
  assert.equal(seenTurnOf({ address: "t2", seen_turn: null }, written), null);
  assert.equal(seenTurnOf({ address: "t2" }, written), null);
});

function ws(): Workspace {
  return {
    sheets: [
      {
        id: "s1",
        root: {
          type: "split",
          dir: "r",
          ratio: 0.5,
          a: { type: "leaf", id: "p1", content: { kind: "term", address: "t1", name: null } },
          b: { type: "leaf", id: "p2", content: { kind: "flow" } },
        },
        focus: "p1",
        title: null,
        pinned: false,
        preview: false,
      },
      {
        id: "s2",
        root: { type: "leaf", id: "p3", content: { kind: "term", address: "t2", name: null } },
        focus: "p3",
        title: null,
        pinned: false,
        preview: false,
      },
    ],
    active: "s1",
    recent: ["s1", "s2"],
    seq: 4,
  };
}

test("lookingAt is every terminal in the current tab while the window is in front", () => {
  assert.deepEqual([...lookingAt({ visible: true, focused: true, workspace: ws() })], ["t1"]);
  assert.deepEqual([...lookingAt({ visible: true, focused: true, workspace: { ...ws(), active: "s2" } })], ["t2"]);
});

test("lookingAt is empty when the window is hidden, in the background or has no tab", () => {
  assert.equal(lookingAt({ visible: false, focused: true, workspace: ws() }).size, 0);
  assert.equal(lookingAt({ visible: true, focused: false, workspace: ws() }).size, 0);
  assert.equal(lookingAt({ visible: true, focused: true, workspace: { ...ws(), active: null } }).size, 0);
});

test("seenWrites writes once per turn for agents on screen, also when the label is missing", () => {
  const terminals = [
    { address: "t1", status: "done", turn: 3, seen_turn: 2 },
    { address: "t2", status: "idle", turn: 1, seen_turn: null },
    { address: "t3", status: "done", turn: 5, seen_turn: 1 },
    { address: "t4", status: null, turn: 2, seen_turn: null },
  ];
  const looking = new Set(["t1", "t2", "t4"]);
  const first = seenWrites(looking, terminals, new Map(), new Map());
  // t3 不在屏幕上，t4 不是 agent（没有 status）。
  assert.deepEqual(first.writes, [
    { address: "t1", turn: 3 },
    { address: "t2", turn: 1 },
  ]);
  assert.deepEqual([...first.looked], [
    ["t1", 3],
    ["t2", 1],
  ]);
  // 同一轮还在屏幕上：不再写（别的客户端标为未读后，没人看的屏幕不会立刻改回去）。
  const again = seenWrites(looking, terminals, first.looked, new Map());
  assert.deepEqual(again.writes, []);
});

test("seenWrites never writes a turn that is already seen and writes again after the next turn", () => {
  const seen = [{ address: "t1", status: "idle", turn: 3, seen_turn: 3 }];
  assert.deepEqual(seenWrites(new Set(["t1"]), seen, new Map(), new Map()).writes, []);
  // 本页刚写过、轮询还没带回来：也不再写。
  const pending = [{ address: "t1", status: "idle", turn: 3, seen_turn: 1 }];
  assert.deepEqual(seenWrites(new Set(["t1"]), pending, new Map(), new Map([["t1", 3]])).writes, []);
  // 又干完一轮：再写。
  const next = [{ address: "t1", status: "done", turn: 4, seen_turn: 3 }];
  assert.deepEqual(seenWrites(new Set(["t1"]), next, new Map([["t1", 3]]), new Map()).writes, [{ address: "t1", turn: 4 }]);
});

test("seenWrites forgets terminals that left the screen so looking again writes again", () => {
  const terminals = [{ address: "t1", status: "done", turn: 2, seen_turn: 1 }];
  const away = seenWrites(new Set(), terminals, new Map([["t1", 2]]), new Map());
  assert.equal(away.looked.size, 0);
  assert.deepEqual(away.writes, []);
  const back = seenWrites(new Set(["t1"]), terminals, away.looked, new Map());
  assert.deepEqual(back.writes, [{ address: "t1", turn: 2 }]);
});

test("settleWritten drops what the poll brought back and terminals that are gone", () => {
  const written = new Map([
    ["t1", 3],
    ["t2", 4],
    ["t3", 1],
  ]);
  const terminals = [
    { address: "t1", seen_turn: 3 },
    { address: "t2", seen_turn: 2 },
  ];
  assert.deepEqual([...settleWritten(written, terminals)], [["t2", 4]]);
  const unchanged = new Map([["t2", 4]]);
  assert.equal(settleWritten(unchanged, terminals), unchanged);
});
