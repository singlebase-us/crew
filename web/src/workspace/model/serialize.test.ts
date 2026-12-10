// 布局 cookie v1：往返、坏值回空、预算裁剪、按项目根分开。

import assert from "node:assert/strict";
import { test } from "node:test";
import { COOKIE_BUDGET, cookieName, deserialize, fnv1a32, migrate, serialize } from "./serialize.ts";
import { leaves } from "./tree.ts";
import { activate, type Content, EMPTY_WORKSPACE, focused, MAX_PANES, open, renameSheet, setPinned, STORED_SHEETS, type Workspace } from "./sheets.ts";

const term = (address: string, name: string | null = null): Content => ({ kind: "term", address, name });
const at = (ws: Workspace, content: Content, where: "tab" | "right" | "down" = "tab") => open(ws, { content, where });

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
  for (let s = 0; s < STORED_SHEETS; s++) {
    const sheet = `s${s + 1}`;
    let root: Workspace["sheets"][number]["root"] = { type: "leaf", id: `p${++n}`, content: term(`t${n}x`, `staff-member-${n}-crew-rs`) };
    for (let p = 1; p < MAX_PANES; p++) {
      root = { type: "split", dir: p % 2 === 0 ? "r" : "c", ratio: 0.5, a: root, b: { type: "leaf", id: `p${++n}`, content: term(`t${n}x`, `staff-member-${n}-crew-rs`) } };
    }
    ws = { ...ws, sheets: [...ws.sheets, { id: sheet, root, focus: `p${n}`, title: null, pinned: false, preview: false }], recent: [sheet, ...ws.recent], active: sheet, seq: n + 1 };
  }
  ws = { ...ws, active: "s3", recent: ["s3", ...ws.recent.filter((id) => id !== "s3")] };
  const value = serialize(ws);
  assert.ok(value.length <= COOKIE_BUDGET, `${value.length} bytes`);
  const back = deserialize(value);
  assert.equal(back.active, "s3");
  assert.ok(back.sheets.length >= 1 && back.sheets.length < STORED_SHEETS);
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

test("a cookie that holds nine panes keeps the first eight instead of emptying the workspace", () => {
  // 一页 9 格（9 > MAX_PANES）是坏掉的布局：以前整页不要，只有一页时工作区就空了。
  let node: Record<string, unknown> = { id: "p1", c: "t", addr: "t1", name: "one" };
  for (let n = 2; n <= MAX_PANES + 1; n++) {
    node = { d: "r", r: 0.5, a: node, b: { id: `p${n}`, c: "t", addr: `t${n}`, name: `s${n}` } };
  }
  const ws = migrate({ v: 1, active: "s1", sheets: [{ id: "s1", f: "p1", n: node }] });
  assert.notEqual(ws, null);
  if (ws === null) return;
  assert.deepEqual(ws.sheets.map((sheet) => sheet.id), ["s1"]);
  assert.equal(ws.sheets.length, 1);
  const only = ws.sheets[0];
  assert.equal(only === undefined ? -1 : leaves(only.root).length, MAX_PANES);
});

test("a cookie that mixes a terminal into a staff page comes back as the staff page alone", () => {
  // 拖格子到员工页标签上会把它变成「员工页 + 终端」的分屏（WK5 评审 P0）：恢复时修回整页。
  const ws = migrate({
    v: 1,
    active: "s2",
    sheets: [
      { id: "s1", f: "p1", n: { id: "p1", c: "t", addr: "t1", name: "one" } },
      { id: "s2", f: "p2", n: { d: "r", r: 0.5, a: { id: "p2", c: "staff", name: "alice" }, b: { id: "p3", c: "t", addr: "t2", name: "two" } } },
    ],
  });
  assert.notEqual(ws, null);
  if (ws === null) return;
  assert.equal(ws.sheets.length, 2);
  const page = ws.sheets[1];
  if (page === undefined) return;
  assert.equal(page.root.type, "leaf");
  assert.deepEqual(page.root, { type: "leaf", id: "p2", content: { kind: "staff", name: "alice" } });
  assert.equal(page.focus, "p2");
});

test("the cookie name is crew-ws- plus the FNV-1a hash of the project root", () => {
  assert.equal(fnv1a32(""), "811c9dc5");
  assert.equal(fnv1a32("a"), "e40c292c");
  assert.equal(fnv1a32("foobar"), "bf9cf968");
  assert.match(cookieName("/home/u/app"), /^crew-ws-[0-9a-f]{8}$/u);
  assert.notEqual(cookieName("/home/u/app"), cookieName("/mnt/c/u/app"));
});

test("only the twelve most recently used tabs are stored", () => {
  // 交互模型 v2 S2：内存里不设上限；cookie 只存最近用过的 12 个。
  let ws = EMPTY_WORKSPACE;
  for (let i = 1; i <= 15; i++) ws = at(ws, term(`t${i}`));
  assert.equal(ws.sheets.length, 15);
  // 回去用一下最早开的那个：它成了最近用过的，应当留下。
  const first = ws.sheets[0]?.id ?? "";
  ws = activate(ws, first);
  const back = deserialize(serialize(ws));
  assert.equal(back.sheets.length, STORED_SHEETS);
  assert.equal(back.active, first);
  const addresses = back.sheets.map((sheet) => {
    const leaf = leaves(sheet.root)[0];
    return leaf?.content.kind === "term" ? leaf.content.address : "";
  });
  // 留下的是最近用过的 12 个（t1 加最后开的 11 个），标签栏顺序不变；t2–t4 不存。
  assert.deepEqual(addresses, ["t1", "t5", "t6", "t7", "t8", "t9", "t10", "t11", "t12", "t13", "t14", "t15"]);
});

test("two staff tabs round-trip in v1", () => {
  // 每个员工一个标签页（O2）：cookie 格式不变，只是可以有多个 staff 叶子。
  let ws = at(EMPTY_WORKSPACE, { kind: "staff", name: "alice" });
  ws = at(ws, { kind: "staff", name: "bob" });
  const value = serialize(ws);
  assert.match(decodeURIComponent(value), /^\{"v":1,/);
  const back = deserialize(value);
  assert.deepEqual(
    back.sheets.map((sheet) => leaves(sheet.root)[0]?.content),
    [
      { kind: "staff", name: "alice" },
      { kind: "staff", name: "bob" },
    ],
  );
  assert.deepEqual(back.sheets, ws.sheets);
  // 同一个员工在 cookie 里出现两次（手改、旧数据）：只留第一个。
  const twice = encodeURIComponent(
    JSON.stringify({
      v: 1,
      active: "s1",
      sheets: [
        { id: "s1", f: "p1", n: { id: "p1", c: "staff", name: "alice" } },
        { id: "s2", f: "p2", n: { id: "p2", c: "staff", name: "alice" } },
      ],
    }),
  );
  assert.equal(deserialize(twice).sheets.length, 1);
});

test("a custom tab title rides in the cookie and older layouts keep working", () => {
  let ws = at(EMPTY_WORKSPACE, term("t14m", "alice-crew-rs"));
  ws = at(ws, term("t15a"), "tab");
  const first = ws.sheets[0]?.id ?? "";
  ws = renameSheet(ws, first, "构建");
  const back = deserialize(serialize(ws));
  assert.equal(back.sheets[0]?.title, "构建");
  // 自动名的那一页不写 `t` 键。
  const json = JSON.parse(decodeURIComponent(serialize(ws))) as { sheets: Record<string, unknown>[] };
  assert.equal("t" in (json.sheets[1] ?? {}), false);
  // 旧 cookie（没有 `t`）：读成没有自定义名，不报错。
  const old = migrate({ v: 1, active: first, mru: [first], sheets: [{ id: first, f: "p1", n: { id: "p1", c: "t", addr: "t14m", name: null } }] });
  assert.equal(old?.sheets[0]?.title, null);
});

test("a pinned tab rides in the cookie and older layouts keep working", () => {
  let ws = at(EMPTY_WORKSPACE, term("t14m"));
  ws = at(ws, term("t15a"), "tab");
  const second = ws.sheets[1]?.id ?? "";
  ws = setPinned(ws, second, true);
  const back = deserialize(serialize(ws));
  assert.deepEqual(back.sheets.map((sheet) => [sheet.id, sheet.pinned]), ws.sheets.map((sheet) => [sheet.id, sheet.pinned]));
  assert.equal(back.sheets[0]?.id, second, "the pinned tab comes back in the left-hand group");
  // 没固定的那页不写 `p` 键。
  const json = JSON.parse(decodeURIComponent(serialize(ws))) as { sheets: Record<string, unknown>[] };
  assert.equal(json.sheets[0]?.["p"], true);
  assert.equal("p" in (json.sheets[1] ?? {}), false);
  // 旧 cookie（没有 `p`）：读成没固定，不报错。
  const old = migrate({ v: 1, active: second, mru: [second], sheets: [{ id: second, f: "p1", n: { id: "p1", c: "t", addr: "t14m", name: null } }] });
  assert.equal(old?.sheets[0]?.pinned, false);
});

test("migrate puts pinned tabs back in front of the others", () => {
  // 手改过 cookie 才可能破这个顺序；`canMoveSheet` / `pinnedCount` 按「前 N 个是固定页」算（评审 P3）。
  const leaf = (id: string, address: string) => ({ id, c: "t", addr: address, name: null });
  const ws = migrate({
    v: 1,
    active: "s1",
    mru: ["s1", "s2", "s3"],
    sheets: [
      { id: "s1", f: "p1", n: leaf("p1", "t1") },
      { id: "s2", f: "p2", n: leaf("p2", "t2"), p: true },
      { id: "s3", f: "p3", n: leaf("p3", "t3") },
    ],
  });
  assert.deepEqual(ws?.sheets.map((sheet) => [sheet.id, sheet.pinned]), [["s2", true], ["s1", false], ["s3", false]]);
  assert.equal(ws?.active, "s1");
});

test("a preview tab rides in the cookie and old layouts stay permanent", () => {
  // 用户 2026-12-02：预览状态要能跨刷新；旧 cookie 没有 `pv`，读出来一律当常驻。
  const preview = open(EMPTY_WORKSPACE, { content: { kind: "staff", name: "alice" }, where: "tab", preview: true });
  const value = serialize(EMPTY_WORKSPACE);
  assert.equal(value.includes("pv"), false);
  const raw = JSON.parse(decodeURIComponent(serialize(preview)));
  assert.equal(raw.sheets[0].pv, true);
  const back = deserialize(serialize(preview));
  assert.equal(back.sheets[0]?.preview, true);
  // 恢复时最多留一个预览：两页都写着预览，第二页按常驻。
  const two = encodeURIComponent(
    JSON.stringify({
      v: 1,
      active: "s2",
      sheets: [
        { id: "s1", f: "p1", n: { id: "p1", c: "flow" }, pv: true },
        { id: "s2", f: "p2", n: { id: "p2", c: "settings" }, pv: true },
      ],
    }),
  );
  const restored = deserialize(two);
  assert.equal(restored.sheets.filter((sheet) => sheet.preview).length, 1);
  assert.equal(restored.sheets[0]?.preview, true);
  assert.equal(restored.sheets[1]?.preview, false);
});

test("a changes page rides in the cookie by address and name, without the one-off pick", () => {
  let ws = at(EMPTY_WORKSPACE, term("m2", "fe-dev-sidebar"));
  ws = at(ws, { kind: "changes", address: "m2", name: "fe-dev-sidebar", pick: { kind: "file", path: "a.txt", staged: true } });
  const back = deserialize(serialize(ws));
  const pages = back.sheets.flatMap((sheet) => leaves(sheet.root).map((leaf) => leaf.content));
  assert.deepEqual(pages, [term("m2", "fe-dev-sidebar"), { kind: "changes", address: "m2", name: "fe-dev-sidebar", pick: null }]);
  // 整页：和员工页 / 设置一样，不和终端拼在同一页里。
  assert.equal(back.sheets.length, 2);
});

test("a cookie holding two changes pages keeps only the first one (the page is a singleton)", () => {
  const value = encodeURIComponent(JSON.stringify({ v: 1, active: "s1", mru: ["s1", "s2"], sheets: [
    { id: "s1", f: "p1", n: { id: "p1", c: "changes", addr: "m2", name: null } },
    { id: "s2", f: "p2", n: { id: "p2", c: "changes", addr: "m3", name: null } },
  ] }));
  const back = deserialize(value);
  assert.equal(back.sheets.length, 1);
  const content = focused(back)?.leaf.content;
  assert.equal(content?.kind === "changes" ? content.address : null, "m2");
});
