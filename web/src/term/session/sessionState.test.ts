// 断开之后的决定：重连、退避、快照、放弃。和拆分之前 TerminalView 里的 diagnose 分支一一对应。

import assert from "node:assert/strict";
import { test } from "node:test";
import {
  afterDrop,
  MAX_QUICK_DROPS,
  NO_RETRIES,
  OFFLINE_RETRY_MAX_MS,
  RECONNECT_MS,
  STABLE_MS,
} from "./sessionState.ts";

test("a drop after a stable connection reconnects at once and keeps the live picture", () => {
  const next = afterDrop(STABLE_MS + 1, { kind: "screen" }, { quickDrops: 2, offline: 3 });
  assert.deepEqual(next, {
    notice: { kind: "lost", retrying: true },
    snapshot: false,
    reconnectMs: RECONNECT_MS,
    retry: { quickDrops: 0, offline: 0 },
  });
});

test("dropping right after connecting several times stops retrying and shows the snapshot", () => {
  let retry = NO_RETRIES;
  for (let i = 1; i < MAX_QUICK_DROPS; i++) {
    const next = afterDrop(10, { kind: "screen" }, retry);
    assert.equal(next.reconnectMs, RECONNECT_MS);
    assert.equal(next.retry.quickDrops, i);
    retry = next.retry;
  }
  const last = afterDrop(10, { kind: "screen" }, retry);
  assert.deepEqual(last.notice, { kind: "lost", retrying: false });
  assert.equal(last.snapshot, true);
  assert.equal(last.reconnectMs, null);
});

test("a handshake that never opened while the screen is readable means the terminal exited", () => {
  const next = afterDrop(null, { kind: "screen" }, { quickDrops: 1, offline: 2 });
  assert.deepEqual(next, { notice: { kind: "exited" }, snapshot: true, reconnectMs: null, retry: { quickDrops: 1, offline: 0 } });
});

test("serve unreachable backs off from 1 s, doubling up to 10 s", () => {
  let retry = NO_RETRIES;
  const delays: (number | null)[] = [];
  for (let i = 0; i < 6; i++) {
    const next = afterDrop(null, { kind: "network" }, retry);
    assert.deepEqual(next.notice, { kind: "offline" });
    delays.push(next.reconnectMs);
    retry = next.retry;
  }
  assert.deepEqual(delays, [1000, 2000, 4000, 8000, OFFLINE_RETRY_MAX_MS, OFFLINE_RETRY_MAX_MS]);
});

test("any other error is shown as is and not retried", () => {
  const err = new Error("no such terminal");
  const next = afterDrop(500, { kind: "error", err }, NO_RETRIES);
  assert.deepEqual(next.notice, { kind: "failed", failure: { err } });
  assert.equal(next.reconnectMs, null);
  assert.equal(next.snapshot, false);
});
