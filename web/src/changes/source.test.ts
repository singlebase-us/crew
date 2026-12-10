// 改动视图的限流层与读取状态（PLAN §4.40.5 / §4.40.7 CH3）：经 `limitedSource` 测，底层换成可控的假 source。

import assert from "node:assert/strict";
import { test } from "node:test";
import type { ChangesDetail, ChangesList, CommitLog, FileDiff, ImageBlob } from "../api/types.ts";
import { limitedSource, RETRY_MS } from "./limiter.ts";
import { failedLoad, historyKey, successfulHead } from "./loadState.ts";
import type { Load } from "./model.ts";
import type { ChangesSource, DiffRequest } from "./source.ts";

interface Gate<T> {
  promise: Promise<T>;
  resolve(value: T): void;
  reject(reason: unknown): void;
}

function gate<T>(): Gate<T> {
  let resolve!: (value: T) => void;
  let reject!: (reason: unknown) => void;
  const promise = new Promise<T>((res, rej) => {
    resolve = res;
    reject = rej;
  });
  return { promise, resolve, reject };
}

const settle = () => new Promise<void>((resolve) => setImmediate(resolve));

/** 记下每次真正发到底层的请求（名字与有没有收到 signal），回复由测试逐个放行。 */
function fakeSource() {
  const sent: string[] = [];
  const signals: (AbortSignal | undefined)[] = [];
  const gates = new Map<string, Gate<unknown>[]>();
  const call = <T>(name: string, signal: AbortSignal | undefined): Promise<T> => {
    sent.push(name);
    signals.push(signal);
    const g = gate<unknown>();
    gates.set(name, [...(gates.get(name) ?? []), g]);
    return g.promise as Promise<T>;
  };
  const answer = (name: string, value: unknown) => gates.get(name)?.shift()?.resolve(value);
  const fail = (name: string, error: unknown) => gates.get(name)?.shift()?.reject(error);
  const source: ChangesSource = {
    list: (signal) => call<ChangesList>("list", signal),
    detail: (address, signal) => call<ChangesDetail>(`detail:${address}`, signal),
    log: (address, skip, limit, signal) => call<CommitLog>(`log:${address}:${skip}:${limit}`, signal),
    commitFiles: (address, sha, signal) => call(`files:${address}:${sha}`, signal),
    diff: (address, request, signal) => call<FileDiff>(`diff:${address}:${request.path}`, signal),
    image: (address, request, signal) => call<ImageBlob>(`image:${address}:${request.path}:${request.side}`, signal),
  };
  return { source, sent, signals, answer, fail };
}

const file = (path: string): DiffRequest => ({ path, orig: null, commit: null, staged: false });
const instant = { delay: async () => {} };

test("at most two requests are in flight and polling goes ahead of queued diffs", async () => {
  const fake = fakeSource();
  const limited = limitedSource(fake.source, instant);
  const a = limited.diff("t1", file("a"));
  const b = limited.diff("t1", file("b"));
  const c = limited.diff("t1", file("c"));
  const detail = limited.detail("t1");
  assert.deepEqual(fake.sent, ["diff:t1:a", "diff:t1:b"]);
  fake.answer("diff:t1:a", {});
  await a;
  await settle();
  assert.deepEqual(fake.sent, ["diff:t1:a", "diff:t1:b", "detail:t1"]);
  fake.answer("diff:t1:b", {});
  await b;
  await settle();
  assert.deepEqual(fake.sent, ["diff:t1:a", "diff:t1:b", "detail:t1", "diff:t1:c"]);
  fake.answer("detail:t1", {});
  fake.answer("diff:t1:c", {});
  await Promise.all([c, detail]);
});

test("the same request in flight is sent once and both callers get the reply", async () => {
  const fake = fakeSource();
  const limited = limitedSource(fake.source, instant);
  const first = limited.detail("t1");
  const second = limited.detail("t1");
  assert.deepEqual(fake.sent, ["detail:t1"]);
  fake.answer("detail:t1", { head: "abc" });
  assert.deepEqual(await Promise.all([first, second]), [{ head: "abc" }, { head: "abc" }]);
});

test("aborting one of two merged callers leaves the other with the reply", async () => {
  const fake = fakeSource();
  const limited = limitedSource(fake.source, instant);
  const controller = new AbortController();
  const cancelled = limited.detail("t1", controller.signal);
  const kept = limited.detail("t1");
  controller.abort();
  await assert.rejects(cancelled, { name: "AbortError" });
  fake.answer("detail:t1", { head: "abc" });
  assert.deepEqual(await kept, { head: "abc" });
});

test("aborting a sent request keeps its slot until the server replies, and the signal is not passed down", async () => {
  const fake = fakeSource();
  const limited = limitedSource(fake.source, instant);
  const controller = new AbortController();
  const aborted = limited.detail("t1", controller.signal);
  void limited.detail("t2");
  const waiting = limited.list();
  controller.abort();
  await assert.rejects(aborted, { name: "AbortError" });
  await settle();
  assert.deepEqual(fake.sent, ["detail:t1", "detail:t2"]);
  assert.deepEqual(fake.signals, [undefined, undefined]);
  fake.answer("detail:t1", {});
  await settle();
  assert.deepEqual(fake.sent, ["detail:t1", "detail:t2", "list"]);
  fake.answer("list", { worktrees: [] });
  await waiting;
});

test("a queued request that every caller aborted is never sent", async () => {
  const fake = fakeSource();
  const limited = limitedSource(fake.source, instant);
  const a = limited.detail("t1");
  const b = limited.detail("t2");
  const controller = new AbortController();
  const queued = limited.log("t1", 0, 30, controller.signal);
  controller.abort();
  await assert.rejects(queued, { name: "AbortError" });
  fake.answer("detail:t1", {});
  fake.answer("detail:t2", {});
  await Promise.all([a, b]);
  await settle();
  assert.deepEqual(fake.sent, ["detail:t1", "detail:t2"]);
});

test("after every caller aborted a sent request, the same request is sent again and the old one still holds its slot", async () => {
  const fake = fakeSource();
  const limited = limitedSource(fake.source, instant);
  const old = new AbortController();
  const stale = limited.diff("t1", file("a"), old.signal);
  old.abort();
  await assert.rejects(stale, { name: "AbortError" });
  // 同一个文件换了版本：新的调用方要真正发出新请求，不并进那个已作废的。
  const fresh = limited.diff("t1", file("a"));
  await settle();
  assert.deepEqual(fake.sent, ["diff:t1:a", "diff:t1:a"]);
  // 孤儿仍占名额：两个都在飞，第三个请求排队。
  const third = limited.detail("t1");
  await settle();
  assert.deepEqual(fake.sent, ["diff:t1:a", "diff:t1:a"]);
  fake.answer("diff:t1:a", "version A");
  await settle();
  assert.deepEqual(fake.sent, ["diff:t1:a", "diff:t1:a", "detail:t1"]);
  fake.answer("diff:t1:a", "version B");
  assert.equal(await fresh, "version B");
  fake.answer("detail:t1", {});
  await third;
});

test("a diff that gets 503 is retried one second apart, three tries at most", async () => {
  const fake = fakeSource();
  const waits: number[] = [];
  const limited = limitedSource(fake.source, {
    delay: async (ms) => {
      waits.push(ms);
    },
  });
  const busy = { status: 503 };
  const ok = limited.image("t1", { ...file("a.png"), side: "new" });
  fake.fail("image:t1:a.png:new", busy);
  await settle();
  fake.fail("image:t1:a.png:new", busy);
  await settle();
  fake.answer("image:t1:a.png:new", { size: 1 });
  assert.deepEqual(await ok, { size: 1 });
  assert.deepEqual(waits, [RETRY_MS, RETRY_MS]);

  const gives = assert.rejects(limited.diff("t1", file("b")), busy);
  for (let i = 0; i < 3; i += 1) {
    fake.fail("diff:t1:b", busy);
    await settle();
  }
  await gives;
  assert.equal(fake.sent.filter((name) => name === "diff:t1:b").length, 3);
});

test("a polling 503 keeps the previous data with no error line; other failures mark it stale", () => {
  const ready: Load<ChangesDetail> = { kind: "ready", data: { head: "abc" } as ChangesDetail, stale: null };
  assert.equal(failedLoad(ready, { status: 503 }, true), null);
  assert.equal(failedLoad<ChangesDetail>(null, { status: 503 }, true), null);
  const offline = new Error("offline");
  assert.deepEqual(failedLoad(ready, offline, true), { ...ready, stale: offline });
  assert.deepEqual(failedLoad<ChangesDetail>(null, offline, true), { kind: "error", error: offline });
  // diff、图片不轮询：重试用完后的 503 照常是错误。
  assert.deepEqual(failedLoad<FileDiff>(null, { status: 503 }, false), { kind: "error", error: { status: 503 } });
});

test("the history key keeps the last successful head while the detail fails or loads", () => {
  const ready = (address: string, head: string | null): Load<ChangesDetail> => ({
    kind: "ready",
    data: { address, head } as ChangesDetail,
    stale: null,
  });
  const remembered = new Map<string, string | null>();
  const key = (detail: Load<ChangesDetail> | null, limit = 30) => historyKey("t1", successfulHead(remembered, "t1", detail), limit);
  assert.equal(key({ kind: "loading" }), null);
  assert.equal(key(ready("t1", "one")), "t1\none\n30");
  assert.equal(key({ kind: "loading" }), "t1\none\n30");
  assert.equal(key({ kind: "error", error: new Error("offline") }), "t1\none\n30");
  assert.equal(key(null), "t1\none\n30");
  assert.equal(key(ready("t2", "other")), "t1\none\n30");
  assert.equal(key(ready("t1", "one"), 60), "t1\none\n60");
  assert.equal(key(ready("t1", "two")), "t1\ntwo\n30");
  assert.equal(key(ready("t1", null)), null);
  assert.equal(historyKey(null, "two", 30), null);
});
