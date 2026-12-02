// 断开之后的决定：静默重连、退避、报错。「终端结束了」不在这里判定（只认关闭码 4000 与列表消失，V2 评审 P2）。

import assert from "node:assert/strict";
import { test } from "node:test";
import {
  afterDrop,
  type DropDecision,
  exitOf,
  LOST_NOTICE_MS,
  NO_RETRIES,
  noticeDelayMs,
  NUDGE_MIN_GAP_MS,
  nudgeNow,
  RECONNECT_MS,
  type Reconnect,
  RETRY_MAX_MS,
  STABLE_MS,
} from "./sessionState.ts";

/** 断线后应当继续重连（不是结束）：断言并收窄类型。 */
function reconnects(next: DropDecision): Reconnect {
  assert.equal(next.end, false);
  if (next.end) throw new Error("unreachable");
  return next;
}

test("a drop after a stable connection reconnects at once and keeps the live picture", () => {
  const next = reconnects(afterDrop(STABLE_MS + 1, { kind: "screen" }, { unstable: 4, offline: 3 }));
  assert.deepEqual(next, { end: false, notice: { kind: "lost" }, reconnectMs: RECONNECT_MS, retry: { unstable: 0, offline: 0 } });
});

test("a refused handshake while the screen is readable reconnects quietly and never ends the session", () => {
  // V2 评审 P2（2026-12-02）：「终端结束了」只认关闭码 4000 与 /api/instances 不再列出；hc 这一次不让 attach
  // 不等于终端退出了，按断线处理：退避重连、不删格子、不放弃，提示照旧满 1 秒才显示。
  let retry = { unstable: 0, offline: 2 };
  const delays: (number | null)[] = [];
  for (let i = 0; i < 8; i++) {
    const next = reconnects(afterDrop(null, { kind: "screen" }, retry));
    assert.deepEqual(next.notice, { kind: "lost" });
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
    const next = reconnects(afterDrop(10, { kind: "screen" }, retry));
    assert.deepEqual(next.notice, { kind: "lost" });
    delays.push(next.reconnectMs);
    retry = next.retry;
  }
  assert.deepEqual(delays, [RECONNECT_MS, 600, 1200, 2400, 4800, 9600]);
  // 连上满 3 秒再断：回到 300 ms。
  assert.deepEqual(reconnects(afterDrop(STABLE_MS, { kind: "screen" }, retry)).retry, { unstable: 0, offline: 0 });
});

test("focusing or typing in a pane that waits to reconnect reconnects at once, at most every 300 ms", () => {
  // Commander 2026-12-02：连续快断时退避会等到 10 s；不加按钮，用户聚焦这个格子或在里面按键时跳过剩下的等待。
  assert.equal(NUDGE_MIN_GAP_MS, RECONNECT_MS);
  // 正在等一次 9.6 s 的退避，上一次握手是 2 s 前：立刻连。
  assert.equal(nudgeNow(7600, 2000), true);
  // 按住一个键：离上一次开始握手不到 300 ms 时不再催。
  assert.equal(nudgeNow(9000, 120), false);
  assert.equal(nudgeNow(9000, NUDGE_MIN_GAP_MS), true);
  // 没有排着的重连（连着、正在握手、别的错误不重试、停放）：什么都不做。
  assert.equal(nudgeNow(null, 5000), false);
  assert.equal(nudgeNow(0, 5000), false);
});

test("a terminal hc no longer knows ends the session when the screen read says 404", () => {
  // V2 评审第二轮 P2：`#term/<地址>` 打开、不在 /api/instances 里的终端收不到「列表消失」；退出后被删掉时
  // `/screen` 回 404（hc 的 not_found）——这是确认过的终点，不是猜，会话结束、格子移除。
  for (const lived of [null, 10, STABLE_MS + 1]) {
    assert.deepEqual(afterDrop(lived, { kind: "missing" }, { unstable: 3, offline: 1 }), { end: true });
  }
  // 读得到画面（哪怕握手被拒）仍然只是断线：继续重连。
  assert.equal(afterDrop(null, { kind: "screen" }, NO_RETRIES).end, false);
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
    const next = reconnects(afterDrop(null, { kind: "network" }, retry));
    assert.deepEqual(next.notice, { kind: "offline" });
    delays.push(next.reconnectMs);
    retry = next.retry;
  }
  assert.deepEqual(delays, [1000, 2000, 4000, 8000, RETRY_MAX_MS, RETRY_MAX_MS]);
});

test("any other error is shown as is and not retried", () => {
  const err = new Error("no such terminal");
  const next = reconnects(afterDrop(500, { kind: "error", err }, NO_RETRIES));
  assert.deepEqual(next.notice, { kind: "failed", failure: { err } });
  assert.equal(next.reconnectMs, null);
});
