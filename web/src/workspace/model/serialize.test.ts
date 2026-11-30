// 布局 cookie v1：往返、坏值回空、预算裁剪、按项目根分开。

import assert from "node:assert/strict";
import { test } from "node:test";
import { COOKIE_BUDGET, cookieName, deserialize, fnv1a32, migrate, serialize } from "./serialize.ts";
import { type Content, EMPTY_WORKSPACE, focused, MAX_PANES, MAX_SHEETS, open, type Workspace } from "./sheets.ts";

const term = (address: string, name: string | null = null): Content => ({ kind: "term", address, name });
const at = (ws: Workspace, content: Content, where: "replace" | "right" | "down" = "replace") => open(ws, { content, where });

test("a workspace round-trips through the cookie value", () => {
  let ws = at(EMPTY_WORKSPACE, term("t14m", "alice-crew-rs"));
  ws = at(ws, term("t15a", "bob-crew-rs"), "right");
  ws = at(ws, { kind: "flow" }, "down");
  ws = at(ws, { kind: "staff", name: "alice" });
  const back = deserialize(serialize(ws));
  assert.deepEqual(back.sheets, ws.sheets);
  assert.equal(back.active, ws.active);
  assert.deepEqual(back.recent, ws.recent);
  assert.ok(back.seq >= ws.seq - 1);
  assert.deepEqual(focused(back)?.leaf.content, { kind: "staff", name: "alice" });
});

test("12 sheets of 8 panes stay within the 3000-byte budget, keeping the current sheet", () => {
  let ws = EMPTY_WORKSPACE;
  let n = 0;
  for (let s = 0; s < MAX_SHEETS; s++) {
    const sheet = `s${s + 1}`;
    let root: Workspace["sheets"][number]["root"] = { type: "leaf", id: `p${++n}`, content: term(`t${n}x`, `staff-member-${n}-crew-rs`) };
    for (let p = 1; p < MAX_PANES; p++) {
      root = { type: "split", dir: p % 2 === 0 ? "r" : "c", ratio: 0.5, a: root, b: { type: "leaf", id: `p${++n}`, content: term(`t${n}x`, `staff-member-${n}-crew-rs`) } };
    }
    ws = { ...ws, sheets: [...ws.sheets, { id: sheet, root, focus: `p${n}` }], recent: [sheet, ...ws.recent], active: sheet, seq: n + 1 };
  }
  ws = { ...ws, active: "s3", recent: ["s3", ...ws.recent.filter((id) => id !== "s3")] };
  const value = serialize(ws);
  assert.ok(value.length <= COOKIE_BUDGET, `${value.length} bytes`);
  const back = deserialize(value);
  assert.equal(back.active, "s3");
  assert.ok(back.sheets.length >= 1 && back.sheets.length < MAX_SHEETS);
  // 丢掉的是最久没看的：留下来的都排在 mru 的前面。
  assert.deepEqual(back.recent, ws.recent.slice(0, back.recent.length));
});

test("a broken, unknown or hostile cookie gives an empty workspace", () => {
  assert.equal(deserialize(null), EMPTY_WORKSPACE);
  assert.equal(deserialize("not json"), EMPTY_WORKSPACE);
  assert.equal(deserialize(encodeURIComponent('{"v":2,"sheets":[]}')), EMPTY_WORKSPACE);
  assert.equal(migrate({ v: 1, sheets: "x" }), null);
  // 重复的面板 id、两页开同一个终端、空地址：那一页不要，别的照常。
  const value = encodeURIComponent(
    JSON.stringify({
      v: 1,
      active: "s1",
      sheets: [
        { id: "s1", f: "p1", n: { id: "p1", c: "t", addr: "t1", name: null } },
        { id: "s2", f: "p2", n: { id: "p2", c: "t", addr: "t1", name: null } },
        { id: "s3", f: "p3", n: { d: "r", r: 7, a: { id: "p3", c: "flow" }, b: { id: "p3", c: "t", addr: "t5" } } },
        { id: "s4", f: "p4", n: { id: "p4", c: "t", addr: "" } },
      ],
    }),
  );
  const ws = deserialize(value);
  assert.deepEqual(ws.sheets.map((sheet) => sheet.id), ["s1"]);
  assert.ok(ws.seq > 4);
});

test("the cookie name is crew-ws- plus the FNV-1a hash of the project root", () => {
  assert.equal(fnv1a32(""), "811c9dc5");
  assert.equal(fnv1a32("a"), "e40c292c");
  assert.equal(fnv1a32("foobar"), "bf9cf968");
  assert.match(cookieName("/home/u/app"), /^crew-ws-[0-9a-f]{8}$/u);
  assert.notEqual(cookieName("/home/u/app"), cookieName("/mnt/c/u/app"));
});
