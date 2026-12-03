// 启动 / 重连时画什么的状态机（PLAN §4.12「启动」）。跑法：make web-test。

import assert from "node:assert/strict";
import { test } from "node:test";
import type { BackendState } from "../api/desktop.ts";
import { BOOT_START, bootView, nextBoot, reconnecting } from "./boot.ts";

const ubuntu = { kind: "wsl", distro: "Ubuntu" } as const;
const connecting: BackendState = { phase: "connecting", location: ubuntu, restart: false };
const restarting: BackendState = { phase: "connecting", location: ubuntu, restart: true };
const ready: BackendState = { phase: "ready", location: ubuntu };
const failed: BackendState = { phase: "failed", location: ubuntu, problem: { message: "m", hint: "h", stderr: [] } };

test("a cold start shows the skeleton until serve is ready, then the app", () => {
  assert.equal(bootView(BOOT_START), "skeleton");
  const waiting = nextBoot(BOOT_START, connecting);
  assert.equal(bootView(waiting), "skeleton");
  assert.equal(reconnecting(waiting), false);
  const up = nextBoot(waiting, ready);
  assert.equal(bootView(up), "app");
  assert.equal(reconnecting(up), false);
});

test("a failed start shows the failure, and Retry goes back through the skeleton", () => {
  const down = nextBoot(nextBoot(BOOT_START, connecting), failed);
  assert.equal(bootView(down), "failed");
  const retry = nextBoot(down, connecting);
  assert.equal(bootView(retry), "skeleton");
  assert.equal(bootView(nextBoot(retry, ready)), "app");
});

test("a serve restart keeps the app on screen with a reconnecting note", () => {
  const up = nextBoot(BOOT_START, ready);
  const again = nextBoot(up, restarting);
  assert.equal(bootView(again), "app");
  assert.equal(reconnecting(again), true);
  assert.equal(reconnecting(nextBoot(again, ready)), false);
});

test("a restart that gives up unmounts the app, so the next start fetches everything again", () => {
  const gaveUp = nextBoot(nextBoot(nextBoot(BOOT_START, ready), restarting), failed);
  assert.equal(bootView(gaveUp), "failed");
  assert.equal(gaveUp.appShown, false);
  // A restart flag after a failure (a late event) does not bring the old app back.
  assert.equal(bootView(nextBoot(gaveUp, restarting)), "skeleton");
});

test("a fresh start while the app is up (not a restart) shows the skeleton", () => {
  assert.equal(bootView(nextBoot(nextBoot(BOOT_START, ready), connecting)), "skeleton");
});
