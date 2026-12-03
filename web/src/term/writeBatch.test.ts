// 写入合批：一帧只写一次；同步输出括起来的重绘整块写；定时器都能取消。

import assert from "node:assert/strict";
import { test } from "node:test";
import {
  type BatchTimers,
  lastSyncBreak,
  MAX_PENDING_BYTES,
  REPLAY_MAX_MS,
  REPLAY_QUIET_MS,
  ReplayHold,
  SYNC_HOLD_MS,
  WriteBatcher,
} from "./writeBatch.ts";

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

/** ReplayHold 的写入记录（转成可读的转义）与假时钟。 */
function replaySetup(): { clock: Clock; written: string[]; hold: ReplayHold; at: { now: number } } {
  const clock = new Clock();
  const written: string[] = [];
  const at = { now: 0 };
  const show = (data: Uint8Array) => new TextDecoder().decode(data).replaceAll("\x1b", "^[").replaceAll("\x18", "^X");
  const hold = new ReplayHold((data) => written.push(show(data)), clock, () => at.now);
  return { clock, written, hold, at };
}

// hc 0.1.22 attach 重放的开头（节选）：CAN、DECSTR、关同步输出、清屏。
const HC_PREAMBLE = "\x18\x1b[!p\x1b[?2026l\x1b[H\x1b[2J";

test("the whole replay of a new connection is one synchronized update, reopened after hc's reset preamble", () => {
  const { clock, written, hold } = replaySetup();
  hold.push(bytes(`${HC_PREAMBLE}line 1\r\n`));
  hold.push(bytes("line 2\r\n"));
  assert.deepEqual(written, ["^[c^[[?2026h^X^[[!p^[[?2026l^[[?2026h^[[H^[[2Jline 1\r\n", "line 2\r\n"]);
  assert.equal(hold.holding, true);
  // 重放停下 REPLAY_QUIET_MS：关同步输出，新画面一次画出来；之后原样写。
  assert.deepEqual(
    clock.timeouts.map((entry) => entry.ms),
    [REPLAY_QUIET_MS],
  );
  clock.expire();
  hold.push(bytes("$ "));
  assert.deepEqual(written.slice(2), ["^[[?2026l", "$ "]);
  assert.equal(hold.holding, false);
});

test("bytes still arriving keep the replay held, and what is still batched is written before it closes", () => {
  const clock = new Clock();
  const written: string[] = [];
  const show = (data: Uint8Array) => new TextDecoder().decode(data).replaceAll("\x1b", "^[");
  let pending: Uint8Array | null = null;
  const hold: ReplayHold = new ReplayHold((data) => written.push(show(data)), clock, () => 0, () => {
    if (pending !== null) hold.push(pending);
    pending = null;
  });
  hold.arrived();
  hold.push(bytes("a"));
  // 又到了一段，还在合批里没写：等「停下」的计时重新开始，只有一个计时器。
  hold.arrived();
  pending = bytes("b");
  assert.equal(clock.timeouts.length, 1);
  clock.expire();
  assert.deepEqual(written, ["^[c^[[?2026ha", "b", "^[[?2026l"]);
  assert.deepEqual(clock.timeouts, []);
});

test("a reset split across two chunks still reopens the synchronized update", () => {
  const { written, hold } = replaySetup();
  hold.push(bytes("a\x1b[?20"));
  hold.push(bytes("26lb"));
  assert.deepEqual(written, ["^[c^[[?2026ha^[[?20", "26l^[[?2026hb"]);
});

test("the replay hold lets go after REPLAY_MAX_MS while output keeps coming", () => {
  const { clock, written, hold, at } = replaySetup();
  hold.push(bytes("a"));
  at.now = REPLAY_MAX_MS - 1;
  hold.push(bytes("b"));
  assert.equal(hold.holding, true);
  at.now = REPLAY_MAX_MS;
  hold.push(bytes("c"));
  assert.deepEqual(written, ["^[c^[[?2026ha", "b", "c", "^[[?2026l"]);
  assert.equal(hold.holding, false);
  assert.deepEqual(clock.timeouts, [], "no quiet timer left behind");
});

test("finishing a replay that never started writes nothing, and finishing twice closes once", () => {
  const { written, hold } = replaySetup();
  hold.finish();
  hold.push(bytes("x"));
  assert.deepEqual(written, ["x"], "a connection dropped before any byte does not reset the screen");
  const other = replaySetup();
  other.hold.push(bytes("y"));
  other.hold.finish();
  other.hold.finish();
  assert.deepEqual(other.written, ["^[c^[[?2026hy", "^[[?2026l"]);
});

test("lastSyncBreak finds RIS, DECSTR and the end of synchronized output, last one wins", () => {
  assert.equal(lastSyncBreak(bytes("plain text")), -1);
  assert.equal(lastSyncBreak(bytes("\x1bcX")), 2);
  assert.equal(lastSyncBreak(bytes("ab\x1b[!pX")), 6);
  assert.equal(lastSyncBreak(bytes("\x1b[!p\x1b[?2026lX")), 12);
  // 开始同步输出不算；被切在上一段末尾、结束在这一段里的算。
  assert.equal(lastSyncBreak(bytes("\x1b[?2026h")), -1);
  assert.equal(lastSyncBreak(bytes("6lX"), [0x1b, 0x5b, 0x3f, 0x32, 0x30, 0x32]), 2);
  assert.equal(lastSyncBreak(bytes("X"), [0x1b, 0x63]), -1, "a reset wholly in the previous chunk was handled there");
});
