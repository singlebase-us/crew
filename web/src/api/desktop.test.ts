// 外壳 `get_desktop` 回复的校验（PLAN §4.31.1）。跑法：make web-test。

import assert from "node:assert/strict";
import { test } from "node:test";
import { desktop, getBackend, loadDesktop, parseBackend, parseDesktop, parseServeEvent } from "./desktop.ts";

const build = { version: "0.0.1", commit: "abc1234" };

test("parseDesktop reads both run locations and the shell data", () => {
  assert.deepEqual(parseDesktop({ location: { kind: "native" }, frame: "custom", api: 2, build, legacyCookie: null }), {
    location: { kind: "native" },
    frame: "custom",
    api: 2,
    build,
    legacyCookie: null,
  });
  assert.deepEqual(
    parseDesktop({ location: { kind: "wsl", distro: "Ubuntu" }, frame: "custom", api: 2, build, legacyCookie: "crew-lang=en" }),
    { location: { kind: "wsl", distro: "Ubuntu" }, frame: "custom", api: 2, build, legacyCookie: "crew-lang=en" },
  );
});

test("parseDesktop treats a missing or malformed reply as no shell", () => {
  for (const bad of [
    undefined,
    null,
    "x",
    {},
    { location: { kind: "native" } },
    { location: { kind: "wsl" }, frame: "custom" },
    { location: { kind: "wsl", distro: "" }, frame: "custom" },
    { location: { kind: "mac" }, frame: "custom" },
  ]) {
    assert.equal(parseDesktop(bad), null, JSON.stringify(bad));
  }
});

test("outside the app (no Tauri global) there is no desktop data", async () => {
  assert.equal(await loadDesktop(), null);
  assert.equal(desktop(), null);
});

test("parseDesktop leaves api and build empty while serve is not connected yet", () => {
  assert.deepEqual(parseDesktop({ location: { kind: "wsl", distro: "Ubuntu" }, frame: "custom", api: null, build: null, legacyCookie: null }), {
    location: { kind: "wsl", distro: "Ubuntu" },
    frame: "custom",
    api: null,
    build: null,
    legacyCookie: null,
  });
});

test("parseBackend reads the three phases and refuses other shapes", () => {
  const ubuntu = { kind: "wsl", distro: "Ubuntu" } as const;
  assert.deepEqual(parseBackend({ phase: "connecting", location: ubuntu, restart: false }), { phase: "connecting", location: ubuntu, restart: false });
  assert.deepEqual(parseBackend({ phase: "connecting", location: null, restart: true }), { phase: "connecting", location: null, restart: true });
  assert.deepEqual(parseBackend({ phase: "ready", location: { kind: "native" } }), { phase: "ready", location: { kind: "native" } });
  assert.deepEqual(
    parseBackend({ phase: "failed", location: ubuntu, problem: { message: "m", hint: "h", stderr: ["a", 1], open_advanced: true } }),
    { phase: "failed", location: ubuntu, problem: { message: "m", hint: "h", stderr: ["a", "1"] } },
  );
  for (const bad of [null, "ready", {}, { phase: "done" }, { phase: "failed", problem: {} }, { phase: "failed" }]) {
    assert.equal(parseBackend(bad), null, JSON.stringify(bad));
  }
});

test("outside the app the backend counts as ready", async () => {
  assert.deepEqual(await getBackend(), { phase: "ready", location: null });
});

test("parseServeEvent reads the staff topic and ignores anything else", () => {
  assert.deepEqual(parseServeEvent('{"topic":"staff"}'), { topic: "staff" });
  assert.deepEqual(parseServeEvent('{"topic":"staff","extra":1}'), { topic: "staff" });
  // 外壳给的是 payload 原文（字符串），已经解析过的对象不认。
  assert.equal(parseServeEvent({ topic: "staff" }), null);
  assert.equal(parseServeEvent('{"topic":"instances"}'), null);
  assert.equal(parseServeEvent("{}"), null);
  assert.equal(parseServeEvent("not json"), null);
  assert.equal(parseServeEvent("null"), null);
  assert.equal(parseServeEvent('"staff"'), null);
  assert.equal(parseServeEvent(undefined), null);
});

test("parseServeEvent reads the hc topic", () => {
  assert.deepEqual(parseServeEvent('{"topic":"hc"}'), { topic: "hc" });
});


test("parseBackend preserves a structured API mismatch", () => {
  const mismatch = { appApi: 8, serveApi: 9, serveVersion: "1.2.3" };
  const state = parseBackend({ phase: "failed", location: null, problem: { message: "m", apiMismatch: mismatch } });
  assert.deepEqual(state?.phase === "failed" ? state.problem.apiMismatch : null, mismatch);
  const bad = parseBackend({ phase: "failed", location: null, problem: { message: "m", apiMismatch: { appApi: "8", serveApi: 9, serveVersion: null } } });
  assert.equal(bad?.phase === "failed" ? bad.problem.apiMismatch : null, undefined);
});
