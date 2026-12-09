// `LiveInstaller` 的状态转换（评审 P1-1）：装一个假的外壳（`globalThis.__TAURI__`，`api/ipc.ts` 在正式构建里认它），
// `/api/hc*` 由每个用例自己回，`backend-state` / `backend-restarted` / `serve-event` 由用例手动触发。

import assert from "node:assert/strict";
import { test } from "node:test";
import { onHcCoreRestarted } from "../api/hc.ts";
import type { WireReply, WireRequest } from "../api/wire.ts";
import { SERVE_RESTARTED, type HcInstaller } from "./hcInstall.ts";
import { createHcInstaller } from "./hcInstaller.ts";

type Route = (request: WireRequest) => WireReply | Promise<WireReply>;

const json = (status: number, value: unknown): WireReply => ({
  status,
  etag: null,
  contentType: "application/json",
  body: JSON.stringify(value),
});

interface FakeShell {
  /** `/api/*` 的回复；用例可以随时换。 */
  route: Route;
  fire(event: string, payload?: unknown): void;
}

/** 装一个新的假外壳（每个用例一个：旧安装器的订阅留在旧的那份里）。serve 一开始就是连上的。 */
function fakeShell(route: Route): FakeShell {
  const handlers = new Map<string, Set<(raw: unknown) => void>>();
  const shell: FakeShell = {
    route,
    fire(event, payload = null) {
      for (const handler of handlers.get(event) ?? []) handler({ payload });
    },
  };
  (globalThis as { __TAURI__?: unknown }).__TAURI__ = {
    core: {
      invoke: async (command: string, args: Record<string, unknown>) => {
        if (command === "get_backend") return { phase: "ready", location: { kind: "native" } };
        if (command === "api") return shell.route(args as unknown as WireRequest);
        throw new Error(`fake shell has no ${command}`);
      },
      Channel: class {},
    },
    event: {
      listen: async (event: string, handler: (raw: unknown) => void) => {
        const set = handlers.get(event) ?? new Set();
        set.add(handler);
        handlers.set(event, set);
        return () => set.delete(handler);
      },
    },
  };
  return shell;
}

/** 让在途的 promise（假 IPC、`getBackend`、订阅生效）都走完。 */
async function settle(): Promise<void> {
  for (let i = 0; i < 10; i += 1) await new Promise((resolve) => setTimeout(resolve, 0));
}

async function started(): Promise<HcInstaller> {
  const installer = createHcInstaller();
  installer.subscribe(() => {});
  await settle();
  return installer;
}

const step = (installer: HcInstaller) => installer.snapshot().dialog?.step ?? null;

const OK = { state: "ok", version: "0.1.21", path: "/usr/local/bin/hc", via: "path", installable: true, problem: null, job: null };
const MISSING = { state: "missing", version: null, path: null, via: null, installable: true, problem: null, job: null };
const job = (over: Record<string, unknown>) => ({
  purpose: "install",
  phase: "running",
  log: [],
  exit_code: null,
  version: null,
  problem: null,
  ...over,
});

/** 按方法与路径回：`hc` 是 `GET /api/hc`，`latest`、`install` 同理。 */
function routes(r: { hc: () => unknown; latest?: () => WireReply; install?: () => WireReply | Promise<WireReply> }): Route {
  return (request) => {
    if (request.method === "GET" && request.path === "/api/hc") return json(200, r.hc());
    if (request.method === "GET" && request.path === "/api/hc/latest" && r.latest) return r.latest();
    if (request.method === "POST" && request.path === "/api/hc/install" && r.install) return r.install();
    return json(404, { error: `no ${request.method} ${request.path}`, hint: "" });
  };
}

test("Later counts for the rest of the run: a reconnect does not ask again", async () => {
  fakeShell(routes({ hc: () => MISSING }));
  const installer = await started();
  assert.equal(step(installer), "missing");
  installer.dismiss();
  assert.equal(step(installer), null);
  // serve 重启（W5）后又问到「没找到」：本次运行不再弹。
  const shell = fakeShell(routes({ hc: () => MISSING }));
  const again = await started();
  again.dismiss();
  shell.fire("backend-restarted");
  await settle();
  assert.equal(step(again), null);
  // 新一次启动（新的安装器）照样问。
  const next = await started();
  assert.equal(step(next), "missing");
});

test("without Later a reconnect asks again", async () => {
  const shell = fakeShell(routes({ hc: () => OK }));
  const installer = await started();
  assert.equal(step(installer), null);
  shell.route = routes({ hc: () => MISSING });
  shell.fire("backend-restarted");
  await settle();
  assert.equal(step(installer), "missing");
});

test("an hc event refetches, the dialog follows the update to done and the core restart is announced once", async () => {
  let view: unknown = OK;
  const shell = fakeShell(
    routes({
      hc: () => view,
      latest: () => json(200, { current: "0.1.21", latest: "0.1.23", newer: true }),
      install: () => {
        view = { ...OK, job: job({ purpose: "update", log: ["a"] }) };
        return json(202, view);
      },
    }),
  );
  let restarts = 0;
  const off = onHcCoreRestarted(() => (restarts += 1));
  try {
    const installer = await started();
    installer.check();
    await settle();
    assert.deepEqual(installer.snapshot().dialog, { step: "update", target: { kind: "local" }, current: "0.1.21", latest: "0.1.23" });
    installer.start();
    await settle();
    assert.equal(step(installer), "installing");
    view = { ...OK, version: "0.1.23", job: job({ purpose: "update", phase: "done", log: ["a", "b"], exit_code: 0, version: "0.1.23" }) };
    shell.fire("serve-event", '{"topic":"hc"}');
    await settle();
    assert.equal(step(installer), "done");
    assert.equal(installer.snapshot().installed?.version, "0.1.23");
    assert.equal(restarts, 1);
    // 再来一次同样的事件：不再重连。
    shell.fire("serve-event", '{"topic":"hc"}');
    await settle();
    assert.equal(restarts, 1);
    // 别的 topic 不重取。
    view = OK;
    shell.fire("serve-event", '{"topic":"staff"}');
    await settle();
    assert.equal(installer.snapshot().installed?.version, "0.1.23");
  } finally {
    off();
  }
});

test("a 409 with a running install follows that install; a refusal shows the serve's reason", async () => {
  let view: unknown = MISSING;
  const refused = { error: "an install is already running", hint: "wait for it to finish" };
  fakeShell(routes({ hc: () => view, install: () => json(409, refused) }));
  const installer = await started();
  view = { ...MISSING, job: job({ log: ["x"] }) };
  installer.start();
  await settle();
  assert.deepEqual(installer.snapshot().dialog, { step: "installing", target: { kind: "local" }, purpose: "install", log: ["x"] });

  fakeShell(routes({ hc: () => MISSING, install: () => json(409, { error: "crew cannot install hc here", hint: "unset CREW_HC" }) }));
  const other = await started();
  other.start();
  await settle();
  assert.deepEqual(other.snapshot().dialog, {
    step: "failed",
    target: { kind: "local" },
    purpose: "install",
    exitCode: null,
    log: [],
    problem: { kind: "serve", error: "crew cannot install hc here", hint: "unset CREW_HC" },
  });
});

test("a refetch while the install request is pending does not override it", async () => {
  let view: unknown = MISSING;
  let answer: (reply: WireReply) => void = () => {};
  const shell = fakeShell(
    routes({ hc: () => view, install: () => new Promise<WireReply>((resolve) => (answer = resolve)) }),
  );
  const installer = await started();
  installer.start();
  await settle();
  // serve 还没登记任务：这时问到的 `job` 是 null，不能把「安装中」改成「serve 重启了」。
  installer.refresh();
  shell.fire("serve-event", '{"topic":"hc"}');
  await settle();
  assert.equal(step(installer), "installing");
  // POST 回来的是开始时的快照，任务其实已经结束：补问一次，以最新的为准，不停在「安装中」。
  view = { ...OK, version: "0.1.23", job: job({ phase: "done", exit_code: 0, version: "0.1.23" }) };
  answer(json(202, { ...MISSING, job: job({}) }));
  await settle();
  assert.equal(step(installer), "done");
});

test("a serve restart during the install turns the dialog into a failure", async () => {
  let view: unknown = MISSING;
  const shell = fakeShell(
    routes({
      hc: () => view,
      install: () => {
        view = { ...MISSING, job: job({ log: ["a"] }) };
        return json(202, view);
      },
    }),
  );
  const installer = await started();
  installer.start();
  await settle();
  assert.equal(step(installer), "installing");
  view = OK; // 新的 serve 不知道这个任务。
  shell.fire("backend-restarted");
  await settle();
  assert.deepEqual(installer.snapshot().dialog, {
    step: "failed",
    target: { kind: "local" },
    purpose: "install",
    exitCode: null,
    log: ["a"],
    problem: { kind: "page", text: SERVE_RESTARTED },
  });
  // 失败页上的「当前版本」来自重新问到的状态。
  assert.equal(installer.snapshot().installed?.version, "0.1.21");
});

test("check for updates says latest or the error in place and opens reinstall for a broken hc", async () => {
  fakeShell(routes({ hc: () => OK, latest: () => json(200, { current: "0.1.21", latest: "0.1.21", newer: false }) }));
  const installer = await started();
  installer.check();
  await settle();
  assert.deepEqual(installer.snapshot().check, { kind: "latest", version: "0.1.21" });
  assert.equal(step(installer), null);

  fakeShell(routes({ hc: () => OK, latest: () => json(502, { error: "cannot fetch", hint: "check the network or proxy, then try again" }) }));
  const failing = await started();
  failing.check();
  await settle();
  assert.equal(failing.snapshot().check?.kind, "error");
  assert.equal(step(failing), null);

  fakeShell(routes({ hc: () => ({ ...OK, state: "broken", version: null, problem: { error: "e", hint: "h" } }) }));
  const broken = await started();
  assert.equal(step(broken), null); // broken 不在启动时弹
  broken.check();
  assert.deepEqual(broken.snapshot().dialog, { step: "missing", target: { kind: "local" }, reinstall: true });
});
