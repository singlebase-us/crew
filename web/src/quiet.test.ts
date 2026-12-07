import assert from "node:assert/strict";
import { test } from "node:test";
import { askFlight, type Flight, IDLE, quietMerge, sameJson, settleFlight } from "./quiet.ts";

const staff = (name: string, title = "Dev") => ({ name, title, agent: "pi", scope: "global", memory_entries: 0 });

test("sameJson compares staff lists by value, order included", () => {
  assert.equal(sameJson([staff("a"), staff("b")], [staff("a"), staff("b")]), true);
  assert.equal(sameJson([staff("a"), staff("b")], [staff("b"), staff("a")]), false);
  assert.equal(sameJson([staff("a")], [staff("a"), staff("b")]), false);
  assert.equal(sameJson([staff("a", "Dev")], [staff("a", "Lead")]), false);
  assert.equal(sameJson({ a: 1 }, { b: 1 }), false);
  assert.equal(sameJson({ a: undefined }, {}), false);
  assert.equal(sameJson([], {}), false);
  assert.equal(sameJson(null, []), false);
  assert.equal(sameJson(null, null), true);
});

type Staff = ReturnType<typeof staff>;
const slot = (data: Staff[] | null, over: Partial<{ key: string; etag: string | null; error: unknown; loading: boolean }> = {}) => ({
  key: "staff",
  data,
  etag: null,
  error: null,
  loading: false,
  ...over,
});

test("quietMerge keeps the same state object when nothing changed", () => {
  const prev = slot([staff("a")]);
  assert.equal(quietMerge(prev, "staff", [staff("a")], null), prev);
});

test("quietMerge takes new data when the list changed", () => {
  const prev = slot([staff("a")]);
  const next = quietMerge(prev, "staff", [staff("a"), staff("b")], null);
  assert.notEqual(next, prev);
  assert.deepEqual(next.data, [staff("a"), staff("b")]);
});

test("quietMerge keeps the old data reference when only the etag changed", () => {
  const prev = slot([staff("a")], { etag: "1" });
  const next = quietMerge(prev, "staff", [staff("a")], "2");
  assert.equal(next.data, prev.data);
  assert.equal(next.etag, "2");
});

test("quietMerge clears an old error once a refresh succeeds", () => {
  const prev = slot([staff("a")], { error: { err: new Error("x") } });
  const next = quietMerge(prev, "staff", [staff("a")], null);
  assert.equal(next.error, null);
  assert.equal(next.data, prev.data);
});

test("quietMerge ignores replies for another key or during a normal load", () => {
  const other = slot([staff("a")], { key: "staff:b" });
  assert.equal(quietMerge(other, "staff", [] as Staff[], null), other);
  const loading = slot([staff("a")], { loading: true });
  assert.equal(quietMerge(loading, "staff", [] as Staff[], null), loading);
});

/** 按顺序回放「要一次 / 回来了」，数一共发了几次请求，返回最后的状态。 */
function replay(steps: readonly ("ask" | "settle")[], from: Flight = IDLE): { runs: number; flight: Flight } {
  let flight = from;
  let runs = 0;
  for (const step of steps) {
    const { next, start } = step === "ask" ? askFlight(flight) : settleFlight(flight);
    flight = next;
    if (start) runs += 1;
  }
  return { runs, flight };
}

test("a refresh asked while one is in flight runs once more after it settles", () => {
  // 第一次发出；在途时又要一次（变化发生在第一次发出之后），回来后必须再发一次，再回来才空闲。
  assert.deepEqual(replay(["ask", "ask"]), { runs: 1, flight: { busy: true, again: true } });
  assert.deepEqual(replay(["ask", "ask", "settle"]), { runs: 2, flight: { busy: true, again: false } });
  assert.deepEqual(replay(["ask", "ask", "settle", "settle"]), { runs: 2, flight: IDLE });
  // 正常加载在途（`busy`）时要的一次，同样在它回来后补。
  assert.deepEqual(replay(["ask", "settle"], { busy: true, again: false }), { runs: 1, flight: { busy: true, again: false } });
  // 没人再要：回来就空闲，不多发。
  assert.deepEqual(replay(["ask", "settle"]), { runs: 1, flight: IDLE });
});

test("many refreshes asked during one flight add only one more run", () => {
  assert.deepEqual(replay(["ask", "ask", "ask", "ask", "ask", "settle", "settle"]), { runs: 2, flight: IDLE });
  // 补跑途中又来了：再补一次，仍然只一次。
  assert.deepEqual(replay(["ask", "ask", "settle", "ask", "ask", "settle", "settle"]), { runs: 3, flight: IDLE });
});
