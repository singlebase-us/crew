// diffCache.ts（crew-rs#435）：缓存只管显示；未提交的改动展开、版本变、刷新都重取，提交里的文件命中就不再取；
// 字节数超上限时丢最久没用的。

import assert from "node:assert/strict";
import { test } from "node:test";
import { cachePlan, VersionedCache } from "./diffCache.ts";

const plan = (over: Partial<Parameters<typeof cachePlan<string>>[0]>) =>
  cachePlan<string>({ identity: "a.txt", commit: null, version: "M.:1:0", generation: 0, cached: undefined, ...over });

test("an uncommitted file is fetched again even when the cache has the same version, showing the cached copy meanwhile", () => {
  const hit = plan({ cached: { version: "M.:1:0", value: "old" } });
  assert.notEqual(hit.requestKey, null);
  assert.equal(hit.stale, "old");
});

test("a new version or a refresh changes the request key, and the older copy stays on screen until the new one arrives", () => {
  const base = plan({ cached: { version: "M.:1:0", value: "old" } }).requestKey;
  const bumped = plan({ version: "M.:2:0", cached: { version: "M.:1:0", value: "old" } });
  assert.notEqual(bumped.requestKey, base);
  assert.equal(bumped.stale, "old");
  assert.notEqual(plan({ generation: 1, cached: { version: "M.:1:0", value: "old" } }).requestKey, base);
});

test("a file in a commit is not fetched again once cached, and a refresh does not refetch it", () => {
  assert.deepEqual(plan({ commit: "abc", cached: { version: "M.:1:0", value: "c" } }), { requestKey: null, stale: "c" });
  assert.deepEqual(plan({ commit: "abc", generation: 3, cached: { version: "M.:1:0", value: "c" } }), { requestKey: null, stale: "c" });
  assert.notEqual(plan({ commit: "abc" }).requestKey, null);
  assert.deepEqual(plan({ identity: null }), { requestKey: null, stale: undefined });
});

test("the cache keeps one copy per file and drops the least recently used past its byte budget", () => {
  const cache = new VersionedCache<string>(10, (value) => value.length);
  cache.set("a", "1", "aaaa");
  cache.set("a", "2", "AAAA");
  assert.deepEqual(cache.peek("a"), { version: "2", value: "AAAA" });
  assert.equal(cache.size, 1);
  cache.set("b", "1", "bbbb");
  cache.peek("a");
  cache.set("c", "1", "cccc");
  assert.equal(cache.peek("b"), undefined);
  assert.equal(cache.peek("a")?.value, "AAAA");
  assert.equal(cache.bytes, 8);
  cache.set("huge", "1", "x".repeat(11));
  assert.equal(cache.peek("huge"), undefined);
  assert.equal(cache.bytes, 8);
});
