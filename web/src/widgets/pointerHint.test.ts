import assert from "node:assert/strict";
import { test } from "node:test";
import { PointerHints, pointRect, type HintTimers } from "./pointerHint.ts";

/** 手动拨的计时器：`fire()` 触发还没取消的那个。 */
function manualTimers(): HintTimers & { fire(): void; pending(): number } {
  const queue = new Map<number, () => void>();
  let seq = 0;
  return {
    set(callback) {
      seq += 1;
      queue.set(seq, callback);
      return seq;
    },
    clear(handle) {
      queue.delete(handle as number);
    },
    fire() {
      const entries = [...queue.entries()];
      queue.clear();
      for (const [, callback] of entries) callback();
    },
    pending: () => queue.size,
  };
}

const rect = { x: 10, y: 20, width: 30, height: 12 };

test("pointer hint waits for the delay before it shows, and hiding first cancels it", () => {
  const timers = manualTimers();
  const hints = new PointerHints(400, timers);
  let calls = 0;
  hints.subscribe(() => calls++);

  hints.show("Open", rect);
  assert.equal(hints.snapshot(), null);
  timers.fire();
  assert.deepEqual(hints.snapshot(), { label: "Open", rect });
  assert.equal(calls, 1);

  hints.hide();
  hints.show("Again", rect);
  hints.hide();
  timers.fire();
  assert.equal(hints.snapshot(), null);
  assert.equal(timers.pending(), 0);
});

test("pointer hint moves straight to the next target while one is open", () => {
  const timers = manualTimers();
  const hints = new PointerHints(400, timers);
  hints.show("first", rect);
  timers.fire();
  const next = { ...rect, x: 200 };
  hints.show("second", next);
  assert.deepEqual(hints.snapshot(), { label: "second", rect: next });
  assert.equal(timers.pending(), 0);
});

test("pointRect covers the pointer arrow so the bubble sits below it", () => {
  assert.deepEqual(pointRect(5, 7), { x: 5, y: 7, width: 1, height: 18 });
});
