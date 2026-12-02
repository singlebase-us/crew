// 断开之后的决定：静默重连、退避、报错。「终端结束了」不在这里判定（只认关闭码 4000 与列表消失，V2 评审 P2）。

import assert from "node:assert/strict";
import { test } from "node:test";
import {
  afterDrop,
  exitOf,
  LOST_NOTICE_MS,
  NO_RETRIES,
  noticeDelayMs,
  RECONNECT_MS,
  RETRY_MAX_MS,
  STABLE_MS,
} from "./sessionState.ts";

test("a drop after a stable connection reconnects at once and keeps the live picture", () => {
  const next = afterDrop(STABLE_MS + 1, { kind: "screen" }, { unstable: 4, offline: 3 });
  assert.deepEqual(next, { notice: { kind: "lost" }, reconnectMs: RECONNECT_MS, retry: { unstable: 0, offline: 0 } });
});

test("a refused handshake while the screen is readable reconnects quietly and never ends the session", () => {
  // V2 评审 P2（2026-12-02）：「终端结束了」只认关闭码 4000 与 /api/instances 不再列出；hc 这一次不让 attach
  // 不等于终端退出了，按断线处理：退避重连、不删格子、不放弃，提示照旧满 1 秒才显示。
  let retry = { unstable: 0, offline: 2 };
  const delays: (number | null)[] = [];
  for (let i = 0; i < 8; i++) {
    const next = afterDrop(null, { kind: "screen" }, retry);
    assert.deepEqual(next.notice, { kind: "lost" });
    assert.ok(!("ended" in next));
    delays.push(next.reconnectMs);
    retry = next.retry;
  }
  assert.deepEqual(delays, [RECONNECT_MS, 600, 1200, 2400, 4800, 9600, RETRY_MAX_MS, RETRY_MAX_MS]);
  assert.deepEqual(retry, { unstable: 8, offline: 0 });
});

test("dropping right after connecting again and again keeps reconnecting with a growing delay", () => {
  // 取代「连续 3 次就不再自动重连、换上快照」：断线一律静默重连（Commander 2026-12-02），只是越来越慢。
  let retry = NO_RETRIES;
  const delays: (number | null)[] = [];
  for (let i = 0; i < 6; i++) {
    const next = afterDrop(10, { kind: "screen" }, retry);
    assert.deepEqual(next.notice, { kind: "lost" });
    delays.push(next.reconnectMs);
    retry = next.retry;
  }
  assert.deepEqual(delays, [RECONNECT_MS, 600, 1200, 2400, 4800, 9600]);
  // 连上满 3 秒再断：回到 300 ms。
  assert.deepEqual(afterDrop(STABLE_MS, { kind: "screen" }, retry).retry, { unstable: 0, offline: 0 });
});

test("a drop shows no notice until it has lasted 1 s", () => {
  const lost = { kind: "lost" } as const;
  assert.equal(LOST_NOTICE_MS, 1000);
  assert.equal(noticeDelayMs(lost, 0), 1000);
  assert.equal(noticeDelayMs(lost, 300), 700);
  assert.equal(noticeDelayMs(lost, 1000), 0);
  assert.equal(noticeDelayMs(lost, 5000), 0);
  // 连不上 serve、别的错误：照旧马上显示。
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
    assert.deepEqual(next.notice, { kind: "offline" });
    delays.push(next.reconnectMs);
    retry = next.retry;
  }
  assert.deepEqual(delays, [1000, 2000, 4000, 8000, RETRY_MAX_MS, RETRY_MAX_MS]);
});

test("any other error is shown as is and not retried", () => {
  const err = new Error("no such terminal");
  const next = afterDrop(500, { kind: "error", err }, NO_RETRIES);
  assert.deepEqual(next.notice, { kind: "failed", failure: { err } });
  assert.equal(next.reconnectMs, null);
});
