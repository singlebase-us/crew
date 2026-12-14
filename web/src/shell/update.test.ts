import assert from "node:assert/strict";
import { test } from "node:test";
import { blockedReason, followOutcome, latestOnly, mismatchAction, nextUpdateStep, updateAllowed, updateErrorText } from "./update.ts";
import type { UpdateJob, UpdateView } from "../api/update.ts";

test("wsl mode updates crew in the distro before the app", () => {
  assert.equal(nextUpdateStep("wsl", "start"), "serve");
  assert.equal(nextUpdateStep("wsl", "running"), "stop");
  assert.equal(nextUpdateStep("wsl", "done"), "app");
});
test("a failed distro update leaves the app alone", () => assert.equal(nextUpdateStep("wsl", "failed"), "stop"));
test("native mode only updates the app", () => assert.equal(nextUpdateStep("native", "start"), "app"));
test("a source build shows the reason instead of a button", () => {
  assert.equal(updateAllowed("wsl", true, false), false);
  assert.equal(updateAllowed("wsl", false, true), false);
  assert.equal(updateAllowed("wsl", true, true), true);
  assert.equal(updateAllowed("native", true, false), true);
  assert.equal(updateAllowed("native", false, true), false);
});
test("api mismatch offers only the appropriate recovery", () => {
  assert.equal(mismatchAction({ appApi: 8, serveApi: 9, serveVersion: "1.2.3" }, true), "app");
  assert.equal(mismatchAction({ appApi: 8, serveApi: 9, serveVersion: null }, true), null);
  assert.equal(mismatchAction({ appApi: 8, serveApi: 9, serveVersion: "1.2.3" }, false), null);
  assert.equal(mismatchAction({ appApi: 8, serveApi: 9, serveVersion: "1.2.3-rc1" }, true), null);
  assert.equal(mismatchAction({ appApi: 8, serveApi: 9, serveVersion: "mock" }, true), null);
  assert.equal(mismatchAction({ appApi: 9, serveApi: 8, serveVersion: "1.2.3" }, true), "serve");
});

test("update errors retain the shell message, hint, and stderr", () => {
  assert.equal(updateErrorText({ message: "download failed", hint: "try again", stderr: ["curl failed"] }), "download failed\ntry again\ncurl failed");
  assert.equal(updateErrorText(new Error("offline")), "offline");
});

const job = (patch: Partial<UpdateJob>): UpdateJob => ({ phase: "running", log: [], problem: null, ...patch });
test("following a distro update waits while the job runs and goes on when it is done", () => {
  assert.deepEqual(followOutcome(job({}), false), { kind: "wait" });
  assert.deepEqual(followOutcome(job({ phase: "done" }), false), { kind: "app" });
});
test("a lost job or a restarted serve means the outcome is unknown", () => {
  assert.deepEqual(followOutcome(null, false), { kind: "failed", error: { kind: "unknown" } });
  assert.deepEqual(followOutcome(job({}), true), { kind: "failed", error: { kind: "unknown" } });
  assert.deepEqual(followOutcome(job({ phase: "done" }), true), { kind: "failed", error: { kind: "unknown" } });
});
test("a failed job shows its problem, else its log", () => {
  assert.deepEqual(followOutcome(job({ phase: "failed", problem: { error: "boom", hint: "retry" } }), false), { kind: "failed", error: { kind: "text", text: "boom\nretry" } });
  assert.deepEqual(followOutcome(job({ phase: "failed", log: ["a", "b"] }), false), { kind: "failed", error: { kind: "text", text: "a\nb" } });
});
const view = (patch: Partial<UpdateView>): UpdateView => ({ current: "1", exe: "/crew", build: "release", updatable: true, problem: null, job: null, ...patch });
test("the blocked reason names the side that cannot update", () => {
  assert.equal(blockedReason("wsl", true, view({})), null);
  assert.deepEqual(blockedReason("wsl", false, view({})), { side: "app" });
  assert.deepEqual(blockedReason("wsl", true, view({ updatable: false, problem: { error: "built from source", hint: "" } })), { side: "serve", text: "built from source" });
  assert.deepEqual(blockedReason("wsl", true, view({ updatable: false })), { side: "serve", text: null });
  assert.equal(blockedReason("native", true, view({ updatable: false })), null);
});

test("starting to follow a job voids a refresh that was already in flight", () => {
  const refreshes = latestOnly();
  const stale = refreshes.next();
  refreshes.invalidate();
  assert.equal(refreshes.isCurrent(stale), false);
  const fresh = refreshes.next();
  assert.equal(refreshes.isCurrent(fresh), true);
  assert.equal(refreshes.isCurrent(stale), false);
});
