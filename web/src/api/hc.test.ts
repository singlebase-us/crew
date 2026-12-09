import assert from "node:assert/strict";
import { test } from "node:test";
import { parseHcLatest, parseHcView } from "./hc.ts";

const SERVE = {
  state: "ok",
  version: "0.1.21",
  path: "/home/u/.local/bin/hc",
  via: "install_dir",
  installable: true,
  problem: null,
  job: { purpose: "update", phase: "failed", log: ["a", "b"], exit_code: 22, version: null, problem: { error: "e", hint: "h" } },
};

test("parseHcView reads the serve reply and rejects other shapes", () => {
  assert.deepEqual(parseHcView(SERVE), {
    state: "ok",
    version: "0.1.21",
    path: "/home/u/.local/bin/hc",
    via: "install_dir",
    installable: true,
    problem: null,
    job: { purpose: "update", phase: "failed", log: ["a", "b"], exitCode: 22, version: null, problem: { error: "e", hint: "h" } },
  });
  assert.deepEqual(parseHcView({ ...SERVE, version: null, path: null, via: null, job: null })?.job, null);
  for (const bad of [
    null,
    [],
    { ...SERVE, state: "gone" },
    { ...SERVE, via: "elsewhere" },
    { ...SERVE, installable: "yes" },
    { ...SERVE, problem: { hint: "h" } },
    { ...SERVE, job: { ...SERVE.job, phase: "queued" } },
    { ...SERVE, job: { ...SERVE.job, exit_code: 1.5 } },
  ]) {
    assert.equal(parseHcView(bad), null, JSON.stringify(bad));
  }
});

test("parseHcLatest reads current, latest and newer", () => {
  assert.deepEqual(parseHcLatest({ current: null, latest: "0.1.23", newer: true }), { current: null, latest: "0.1.23", newer: true });
  assert.equal(parseHcLatest({ current: "0.1.21", latest: 23, newer: true }), null);
  assert.equal(parseHcLatest({ latest: "0.1.23", newer: false }), null);
});
