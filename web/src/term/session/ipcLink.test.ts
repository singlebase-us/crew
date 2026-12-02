// 终端流经 IPC 的页面侧（PLAN §4.31.1）：事件映射、字节解码、命令排队与顺序。跑法：make web-test。

import assert from "node:assert/strict";
import { test } from "node:test";
import { bytesOf, deliverEvent, IpcLinkState } from "./ipcLink.ts";
import type { LinkEvents } from "./link.ts";

function recorder(): LinkEvents & { log: string[] } {
  const log: string[] = [];
  return {
    log,
    open: () => log.push("open"),
    text: (text) => log.push(`text ${text}`),
    data: (bytes) => log.push(`data ${bytes.length}`),
    close: (code, reason) => log.push(`close ${code} ${reason}`),
  };
}

test("a size event opens the link and replays the size as the first text frame", () => {
  const r = recorder();
  assert.equal(deliverEvent({ type: "size", cols: 80, rows: 24 }, r), "open");
  assert.deepEqual(r.log, ["open", 'text {"cols":80,"rows":24}']);
});

test("closed passes the code and reason through; error is a failed handshake (1006)", () => {
  const r = recorder();
  deliverEvent({ type: "closed", code: 4000, reason: '{"exit_code":1}' }, r);
  deliverEvent({ type: "closed", code: 1012, reason: "backend-restarted" }, r);
  deliverEvent({ type: "error", status: 404, error: "no such terminal", hint: "x" }, r);
  assert.deepEqual(r.log, ['close 4000 {"exit_code":1}', "close 1012 backend-restarted", "close 1006 no such terminal"]);
  assert.equal(deliverEvent({ type: "what" }, r), null);
  assert.equal(deliverEvent(null, r), null);
});

test("bytesOf accepts an ArrayBuffer, a typed array or a number array", () => {
  assert.deepEqual(bytesOf(new Uint8Array([1, 2]).buffer), new Uint8Array([1, 2]));
  assert.deepEqual(bytesOf(new Uint8Array([0, 1, 2, 3]).subarray(1, 3)), new Uint8Array([1, 2]));
  assert.deepEqual(bytesOf([7, 8]), new Uint8Array([7, 8]));
  assert.equal(bytesOf("x"), null);
});

/** 假 invoke：记下每次调用，手动放行，检验「一条结束才发下一条」。 */
function fakeInvoke() {
  const calls: string[] = [];
  const pending: (() => void)[] = [];
  const call = (command: string, args: Record<string, unknown>) => {
    calls.push(`${command} ${JSON.stringify(args)}`);
    return new Promise<unknown>((resolve) => pending.push(() => resolve(undefined)));
  };
  const release = async () => {
    pending.shift()?.();
    await new Promise((resolve) => setTimeout(resolve, 0));
  };
  return { calls, call, release };
}

test("commands wait for the stream id and go out one at a time, in order", async () => {
  const f = fakeInvoke();
  const state = new IpcLinkState(f.call);
  state.ack(10);
  state.send("term_input", { data: [97] });
  state.ack(5);
  assert.deepEqual(f.calls, [], "nothing goes out before term_open returns an id");
  state.opened(3);
  // 拿到 id 之前的流控合成一条、排在最前（与键入互不相干，先放掉窗口）。
  assert.deepEqual(f.calls, ['term_ack {"bytes":15,"id":3}']);
  state.send("term_text", { text: "{}" });
  await f.release();
  assert.deepEqual(f.calls.slice(1), ['term_input {"data":[97],"id":3}']);
  await f.release();
  assert.deepEqual(f.calls.slice(2), ['term_text {"text":"{}","id":3}']);
  await f.release();
  assert.equal(f.calls.length, 3);
});

test("closing drops queued commands and sends a single term_close, even before the id is known", async () => {
  const early = fakeInvoke();
  const before = new IpcLinkState(early.call);
  before.send("term_input", { data: [1] });
  before.close();
  before.close();
  before.opened(9);
  assert.deepEqual(early.calls, ['term_close {"id":9}']);

  const late = fakeInvoke();
  const after = new IpcLinkState(late.call);
  after.opened(4);
  after.send("term_text", { text: "{}" });
  after.send("term_input", { data: [2] });
  after.close();
  after.send("term_input", { data: [3] });
  after.ack(1);
  await late.release();
  assert.deepEqual(late.calls, ['term_text {"text":"{}","id":4}', 'term_close {"id":4}']);
});
