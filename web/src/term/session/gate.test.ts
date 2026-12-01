// 握手闸门：一次一个、聚焦的先放、卡住的握手 3 秒后不再挡着后面（架构评审 R2）。

import assert from "node:assert/strict";
import { test } from "node:test";
import { type GateTimers, HANDSHAKE_TIMEOUT_MS, HandshakeGate } from "./gate.ts";

interface Fake {
  name: string;
  eager: boolean;
  ended: boolean;
}

function setup() {
  let now = 0;
  let nextId = 1;
  const pending = new Map<number, { at: number; run: () => void }>();
  const timers: GateTimers = {
    set: (run, ms) => {
      const id = nextId++;
      pending.set(id, { at: now + ms, run });
      return id;
    },
    clear: (id) => {
      pending.delete(id);
    },
  };
  const advance = (ms: number) => {
    now += ms;
    for (const [id, entry] of [...pending]) {
      if (entry.at <= now) {
        pending.delete(id);
        entry.run();
      }
    }
  };
  const resumed: string[] = [];
  // 被放行的会话立刻来拿闸门（真实的会话在 resume 里量尺寸、connect、claim）。
  const gate: HandshakeGate<Fake> = new HandshakeGate<Fake>(
    (s) => {
      resumed.push(s.name);
      if (!s.ended) gate.claim(s);
    },
    (s) => s.eager,
    (s) => s.ended,
    timers,
  );
  return { gate, advance, resumed };
}

const fake = (name: string, eager = false): Fake => ({ name, eager, ended: false });

test("one handshake at a time; the focused one goes first when the gate frees up", () => {
  const { gate, resumed } = setup();
  const a = fake("a");
  const b = fake("b");
  const c = fake("c", true);
  assert.equal(gate.claim(a), true);
  assert.equal(gate.claim(b), false);
  assert.equal(gate.claim(c), false);
  gate.done(a);
  assert.deepEqual(resumed, ["c"]);
  assert.equal(gate.current, c);
  gate.done(c);
  assert.deepEqual(resumed, ["c", "b"]);
  gate.done(b);
  assert.equal(gate.current, null);
});

test("a handshake stuck past the timeout no longer holds up the panes behind it", () => {
  const { gate, advance, resumed } = setup();
  const slow = fake("slow");
  const next = fake("next");
  gate.claim(slow);
  gate.claim(next);
  advance(HANDSHAKE_TIMEOUT_MS - 1);
  assert.deepEqual(resumed, []);
  advance(1);
  assert.deepEqual(resumed, ["next"]);
  assert.equal(gate.current, next);
  // 卡住的那个后来有了结果：不影响现在拿着闸门的会话。
  gate.done(slow);
  assert.equal(gate.current, next);
  // 新主人自己的上限从拿到闸门时重新算。
  advance(HANDSHAKE_TIMEOUT_MS);
  assert.equal(gate.current, null);
});

test("a finished handshake cancels its timeout", () => {
  const { gate, advance, resumed } = setup();
  const a = fake("a");
  const b = fake("b");
  gate.claim(a);
  gate.done(a);
  gate.claim(b);
  advance(HANDSHAKE_TIMEOUT_MS - 1);
  // a 的计时器早就取消了，不会在这时把 b 的闸门交出去。
  assert.equal(gate.current, b);
  assert.deepEqual(resumed, []);
});

test("ended sessions are skipped and never hold the gate", () => {
  const { gate, resumed } = setup();
  const a = fake("a");
  const gone = fake("gone");
  const c = fake("c");
  gate.claim(a);
  gate.claim(gone);
  gate.claim(c);
  gone.ended = true;
  gate.done(a);
  // gone 被放行但连不上（已结束），闸门接着给 c。
  assert.deepEqual(resumed, ["gone", "c"]);
  assert.equal(gate.current, c);
  c.ended = true;
  assert.equal(gate.claim(fake("d")), true);
  gate.forget(c);
});
