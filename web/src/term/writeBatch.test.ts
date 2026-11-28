// 写入合批：一帧只写一次；同步输出括起来的重绘整块写；定时器都能取消。

import assert from "node:assert/strict";
import { test } from "node:test";
import { type BatchTimers, MAX_PENDING_BYTES, replacing, SYNC_HOLD_MS, WriteBatcher } from "./writeBatch.ts";

/** 假定时器：手动触发，记下还挂着几个。 */
class Clock implements BatchTimers {
  frames: (() => void)[] = [];
  timeouts: { callback: () => void; ms: number }[] = [];

  frame(callback: () => void): () => void {
    this.frames.push(callback);
    return () => {
      this.frames = this.frames.filter((entry) => entry !== callback);
    };
  }

  timeout(callback: () => void, ms: number): () => void {
    const entry = { callback, ms };
    this.timeouts.push(entry);
    return () => {
      this.timeouts = this.timeouts.filter((other) => other !== entry);
    };
  }

  nextFrame(): void {
    const due = this.frames;
    this.frames = [];
    for (const callback of due) callback();
  }

  expire(): void {
    const due = this.timeouts;
    this.timeouts = [];
    for (const entry of due) entry.callback();
  }
}

const bytes = (text: string): Uint8Array => new TextEncoder().encode(text);

function setup(): { clock: Clock; written: string[]; batcher: WriteBatcher } {
  const clock = new Clock();
  const written: string[] = [];
  const batcher = new WriteBatcher((data) => written.push(new TextDecoder().decode(data)), clock);
  return { clock, written, batcher };
}

test("chunks that arrive within one frame are written once, in order", () => {
  const { clock, written, batcher } = setup();
  batcher.push(bytes("one "));
  batcher.push(bytes("two "));
  batcher.push(bytes("three"));
  assert.deepEqual(written, [], "nothing is written before the frame");
  assert.equal(clock.frames.length, 1, "one frame is requested for the whole batch");
  clock.nextFrame();
  assert.deepEqual(written, ["one two three"]);
  clock.nextFrame();
  assert.deepEqual(written, ["one two three"], "an empty frame writes nothing");
});

test("a synchronized update is held until its end marker, then written as one block", () => {
  const { clock, written, batcher } = setup();
  batcher.push(bytes("\x1b[?2026hframe part 1 "));
  assert.equal(clock.frames.length, 0, "no frame while the update is open");
  assert.deepEqual(clock.timeouts.map((entry) => entry.ms), [SYNC_HOLD_MS]);
  batcher.push(bytes("part 2 "));
  assert.equal(clock.timeouts.length, 1, "the hold timer is not restarted by every chunk");
  batcher.push(bytes("part 3\x1b[?2026l"));
  assert.equal(clock.timeouts.length, 0, "the end marker cancels the hold");
  clock.nextFrame();
  assert.deepEqual(written, ["\x1b[?2026hframe part 1 part 2 part 3\x1b[?2026l"]);
});

test("a marker split across two chunks is still recognised", () => {
  const { clock, written, batcher } = setup();
  batcher.push(bytes("before\x1b[?20"));
  assert.equal(clock.frames.length, 1);
  batcher.push(bytes("26hinside"));
  assert.equal(clock.frames.length, 0, "the begin marker was completed by the second chunk");
  batcher.push(bytes("\x1b[?2026"));
  batcher.push(bytes("l"));
  clock.nextFrame();
  assert.deepEqual(written, ["before\x1b[?2026hinside\x1b[?2026l"]);
});

test("the last marker in a chunk decides", () => {
  const { clock, batcher } = setup();
  batcher.push(bytes("\x1b[?2026ha\x1b[?2026l\x1b[?2026hb"));
  assert.equal(clock.frames.length, 0, "ends inside an open update");
  batcher.push(bytes("\x1b[?2026l\x1b[?2026hc\x1b[?2026l"));
  assert.equal(clock.frames.length, 1, "ends after a closed update");
});

test("an update that never ends is written after the hold time and later output flows again", () => {
  const { clock, written, batcher } = setup();
  batcher.push(bytes("\x1b[?2026hstuck"));
  clock.expire();
  assert.deepEqual(written, ["\x1b[?2026hstuck"]);
  batcher.push(bytes("more"));
  assert.equal(clock.frames.length, 1, "back to one write per frame");
  clock.nextFrame();
  assert.deepEqual(written, ["\x1b[?2026hstuck", "more"]);
});

test("a large backlog is written at once instead of waiting for a frame", () => {
  const { clock, written, batcher } = setup();
  batcher.push(bytes("\x1b[?2026h"));
  batcher.push(new Uint8Array(MAX_PENDING_BYTES));
  assert.equal(written.length, 1, "a hidden tab runs no frames; the backlog must not grow without bound");
  assert.equal(written[0]?.length, "\x1b[?2026h".length + MAX_PENDING_BYTES);
  assert.equal(clock.frames.length + clock.timeouts.length, 0, "no timer is left behind");
});

test("flush writes what is pending right away and cancels the timers", () => {
  const { clock, written, batcher } = setup();
  batcher.push(bytes("tail"));
  batcher.flush();
  assert.deepEqual(written, ["tail"]);
  assert.equal(clock.frames.length, 0);
  batcher.flush();
  assert.deepEqual(written, ["tail"]);
});

test("dispose drops pending bytes, cancels the timers and ignores later chunks", () => {
  const { clock, written, batcher } = setup();
  batcher.push(bytes("pending"));
  batcher.dispose();
  assert.equal(clock.frames.length, 0);
  batcher.push(bytes("late"));
  batcher.flush();
  clock.nextFrame();
  assert.deepEqual(written, []);
});

test("replacing wraps the first bytes of a new terminal in a reset and one synchronized update", () => {
  const out = replacing(new TextEncoder().encode("hi"));
  assert.deepEqual(Array.from(out), [
    0x1b, 0x63, // RIS
    0x1b, 0x5b, 0x3f, 0x32, 0x30, 0x32, 0x36, 0x68, // ESC[?2026h
    0x68, 0x69, // hi
    0x1b, 0x5b, 0x3f, 0x32, 0x30, 0x32, 0x36, 0x6c, // ESC[?2026l
  ]);
});
