// xterm 归格子的登记：同一格子换终端时接手；会话搬走以后，旧格子不再把它的 xterm 交给别人（评审 A3）。

import assert from "node:assert/strict";
import { test } from "node:test";
import { donorFor, moveSlot, occupy, vacate } from "./slots.ts";

interface Fake {
  name: string;
  slot: string;
}

const session = (name: string, slot: string): Fake => ({ name, slot });

test("a new session in the same pane takes over the previous session's xterm", () => {
  const slots = new Map<string, Fake>();
  const a = session("a", "p1");
  occupy(slots, a);
  const b = session("b", "p1");
  assert.equal(donorFor(slots, b), a);
  occupy(slots, b);
  assert.equal(slots.get("p1"), b);
  // 自己不是自己的捐出者。
  assert.equal(donorFor(slots, b), null);
});

test("two panes swapping their terminals both keep their own xterm", () => {
  const slots = new Map<string, Fake>();
  const a = session("a", "p1");
  const b = session("b", "p2");
  occupy(slots, a);
  occupy(slots, b);
  // 同一次提交里对换：a 去 p2，b 去 p1；之后两边各自挂载，先后不定。
  moveSlot(slots, a, "p2");
  moveSlot(slots, b, "p1");
  for (const order of [[a, b], [b, a]] as const) {
    const book = new Map(slots);
    for (const s of order) {
      assert.equal(donorFor(book, s), null, `${s.name} must not take another session's xterm`);
      occupy(book, s);
    }
    assert.equal(book.get("p1"), b);
    assert.equal(book.get("p2"), a);
  }
});

test("a session that moved away is never a donor for its old pane", () => {
  const slots = new Map<string, Fake>();
  const a = session("a", "p1");
  occupy(slots, a);
  // 登记过期的情形（直接改了 slot、没走 moveSlot）：也不交。
  a.slot = "p5";
  assert.equal(donorFor(slots, session("c", "p1")), null);
});

test("an ended session frees its pane only if it still holds it", () => {
  const slots = new Map<string, Fake>();
  const a = session("a", "p1");
  const b = session("b", "p1");
  occupy(slots, a);
  occupy(slots, b);
  vacate(slots, a);
  assert.equal(slots.get("p1"), b);
  vacate(slots, b);
  assert.equal(slots.has("p1"), false);
});
