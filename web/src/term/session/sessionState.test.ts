// 断开之后的决定：重连、退避、快照、放弃。和拆分之前 TerminalView 里的 diagnose 分支一一对应。

import assert from "node:assert/strict";
import { test } from "node:test";
import {
  afterDrop,
  exitOf,
  LOST_NOTICE_MS,
  MAX_QUICK_DROPS,
  NO_RETRIES,
  noticeDelayMs,
  OFFLINE_RETRY_MAX_MS,
  RECONNECT_MS,
  STABLE_MS,
} from "./sessionState.ts";

test("a drop after a stable connection reconnects at once and keeps the live picture", () => {
  const next = afterDrop(STABLE_MS + 1, { kind: "screen" }, { quickDrops: 2, offline: 3 });
  assert.deepEqual(next, {
    ended: false,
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
    assert.ok(!next.ended);
    assert.equal(next.reconnectMs, RECONNECT_MS);
    assert.equal(next.retry.quickDrops, i);
    retry = next.retry;
  }
  const last = afterDrop(10, { kind: "screen" }, retry);
  assert.ok(!last.ended);
  assert.deepEqual(last.notice, { kind: "lost", retrying: false });
  assert.equal(last.snapshot, true);
  assert.equal(last.reconnectMs, null);
});

test("a refused handshake while the screen is readable ends the session instead of showing a notice", () => {
  // §4.26 交互模型 v2 X1：没有最后画面、没有「已退出」提示层，格子由工作区移除。
  const next = afterDrop(null, { kind: "screen" }, { quickDrops: 1, offline: 2 });
  assert.deepEqual(next, { ended: true });
});

test("a drop shows no notice until it has lasted 1 s", () => {
  const lost = { kind: "lost", retrying: true } as const;
  assert.equal(LOST_NOTICE_MS, 1000);
  assert.equal(noticeDelayMs(lost, 0), 1000);
  assert.equal(noticeDelayMs(lost, 300), 700);
  assert.equal(noticeDelayMs(lost, 1000), 0);
  assert.equal(noticeDelayMs(lost, 5000), 0);
  // 不再自动重连、连不上 serve、别的错误：照旧马上显示。
  assert.equal(noticeDelayMs({ kind: "lost", retrying: false }, 0), 0);
  assert.equal(noticeDelayMs({ kind: "offline" }, 0), 0);
  assert.equal(noticeDelayMs({ kind: "failed", failure: { err: new Error("x") } }, 0), 0);
});

test("close code 4000 ends the session and carries the exit code from the reason", () => {
  assert.deepEqual(exitOf(4000, '{"exit_code":3}'), { exitCode: 3 });
  assert.deepEqual(exitOf(4000, '{"exit_code":0}'), { exitCode: 0 });
  assert.deepEqual(exitOf(4000, '{"exit_code":null}'), { exitCode: null });
  // reason 坏了也算结束，只是不知道退出码。
  assert.deepEqual(exitOf(4000, ""), { exitCode: null });
  assert.deepEqual(exitOf(4000, '{"exit_code":"3"}'), { exitCode: null });
  // 其余关闭码照常诊断。
  assert.equal(exitOf(1000, '{"exit_code":3}'), null);
  assert.equal(exitOf(1006, ""), null);
});

test("serve unreachable backs off from 1 s, doubling up to 10 s", () => {
  let retry = NO_RETRIES;
  const delays: (number | null)[] = [];
  for (let i = 0; i < 6; i++) {
    const next = afterDrop(null, { kind: "network" }, retry);
    assert.ok(!next.ended);
    assert.deepEqual(next.notice, { kind: "offline" });
    delays.push(next.reconnectMs);
    retry = next.retry;
  }
  assert.deepEqual(delays, [1000, 2000, 4000, 8000, OFFLINE_RETRY_MAX_MS, OFFLINE_RETRY_MAX_MS]);
});

test("any other error is shown as is and not retried", () => {
  const err = new Error("no such terminal");
  const next = afterDrop(500, { kind: "error", err }, NO_RETRIES);
  assert.ok(!next.ended);
  assert.deepEqual(next.notice, { kind: "failed", failure: { err } });
  assert.equal(next.reconnectMs, null);
  assert.equal(next.snapshot, false);
});
