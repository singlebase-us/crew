import assert from "node:assert/strict";
import { test } from "node:test";
import { legacyEntries, migrateLegacy, MIGRATED_KEY, type PrefStore } from "./prefs.ts";

function memory(initial: Record<string, string> = {}): PrefStore & { data: Map<string, string> } {
  const data = new Map(Object.entries(initial));
  return {
    data,
    getItem: (key) => data.get(key) ?? null,
    setItem: (key, value) => void data.set(key, value),
    removeItem: (key) => void data.delete(key),
  };
}

test("legacyEntries keeps only the crew preference cookies, values verbatim", () => {
  assert.deepEqual(
    legacyEntries("crew_token_4317=abc; crew-lang=zh-CN; crew-ws-1a2b3c4d=v1.x%7Cy; other=1; crew-aside-w=280; crew-term="),
    [
      ["crew-lang", "zh-CN"],
      ["crew-ws-1a2b3c4d", "v1.x%7Cy"],
      ["crew-aside-w", "280"],
    ],
  );
});

test("migrateLegacy copies once and never overwrites a newer value", () => {
  const store = memory({ "crew-lang": "en" });
  migrateLegacy("crew-lang=zh-CN; crew-term=font:14", store);
  assert.equal(store.data.get("crew-lang"), "en");
  assert.equal(store.data.get("crew-term"), "font:14");
  assert.equal(store.data.get(MIGRATED_KEY), "1");
  store.data.delete("crew-term");
  migrateLegacy("crew-term=font:20", store);
  assert.equal(store.data.get("crew-term"), undefined);
});

test("migrateLegacy without a legacy cookie still marks the store as migrated", () => {
  const store = memory();
  migrateLegacy(null, store);
  assert.deepEqual([...store.data.keys()], [MIGRATED_KEY]);
});
