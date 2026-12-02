// 外壳 `get_desktop` 回复的校验（PLAN §4.31.1）。跑法：make web-test。

import assert from "node:assert/strict";
import { test } from "node:test";
import { desktop, loadDesktop, parseDesktop } from "./desktop.ts";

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
