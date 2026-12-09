import assert from "node:assert/strict";
import { test } from "node:test";
import type { HcJob, HcView } from "../api/hc.ts";
import {
  checkOutcome,
  coreRestarted,
  dirOf,
  followView,
  installedOf,
  jobState,
  SERVE_RESTARTED,
  sectionAction,
  hcDialogView,
  hcTarget,
  installCommand,
  INSTALL_PS1,
  INSTALL_SH,
  logTail,
  targetInSentence,
  targetName,
  type HcInstallState,
  type HcTarget,
} from "./hcInstall.ts";

const WSL: HcTarget = { kind: "wsl", distro: "Ubuntu" };
const WINDOWS: HcTarget = { kind: "windows" };
const LOCAL: HcTarget = { kind: "local" };

test("windows installs with the PowerShell command and everything else with the sh command", () => {
  assert.equal(installCommand(WINDOWS), 'powershell -c "irm https://releases.herdr.dev/core/install.ps1 | iex"');
  assert.equal(installCommand(WSL), "curl -fsSL https://releases.herdr.dev/core/install.sh | sh");
  assert.equal(installCommand(LOCAL), INSTALL_SH);
  assert.notEqual(INSTALL_SH, INSTALL_PS1);
});

test("a WSL run location installs into that distribution, a native one into the host", () => {
  assert.deepEqual(hcTarget({ kind: "wsl", distro: "Debian" }, true), { kind: "wsl", distro: "Debian" });
  assert.deepEqual(hcTarget({ kind: "native" }, true), WINDOWS);
  assert.deepEqual(hcTarget({ kind: "native" }, false), LOCAL);
});

test("the target name carries the distribution", () => {
  assert.deepEqual(targetName(WSL), { msg: "WSL: {distro}", params: { distro: "Ubuntu" } });
  assert.deepEqual(targetName(WINDOWS), { msg: "Windows" });
  assert.deepEqual(targetName(LOCAL), { msg: "This computer" });
});

const ids = (state: HcInstallState) => hcDialogView(state).actions.map((a) => `${a.id}${a.primary ? "*" : ""}`);

test("missing and update show the command and put the install button last as primary", () => {
  assert.deepEqual(ids({ step: "missing", target: WSL }), ["later", "install*"]);
  assert.deepEqual(ids({ step: "update", target: WSL, current: "0.1.21", latest: "0.1.23" }), ["later", "update*"]);
  for (const state of [{ step: "missing", target: WSL }, { step: "update", target: LOCAL, current: "1", latest: "2" }] as const) {
    const view = hcDialogView(state);
    assert.equal(view.command, "copyable");
    assert.equal(view.log, "none");
    assert.equal(view.closable, true);
  }
});

test("installing cannot be closed and has no buttons", () => {
  const view = hcDialogView({ step: "installing", target: WINDOWS, purpose: "install", log: [] });
  assert.equal(view.closable, false);
  assert.deepEqual(view.actions, []);
  assert.equal(view.command, "running");
  assert.equal(view.log, "live");
  assert.equal(hcDialogView({ step: "installing", target: WINDOWS, purpose: "update", log: [] }).title.msg, "Updating herdr-core…");
});

test("done reports the version and only offers Done", () => {
  const view = hcDialogView({ step: "done", target: WSL, purpose: "install", version: "0.1.23" });
  assert.deepEqual(ids({ step: "done", target: WSL, purpose: "install", version: "0.1.23" }), ["done*"]);
  assert.deepEqual(view.lead, { msg: "herdr-core {version} is installed on {target}.", params: { version: "0.1.23" } });
});

test("failed shows the exit code, the log tail and offers retry, copy and close", () => {
  const state: HcInstallState = { step: "failed", target: LOCAL, purpose: "install", exitCode: 22, log: ["a"] };
  const view = hcDialogView(state);
  assert.deepEqual(ids(state), ["close", "retry*"]);
  assert.equal(view.copyAction, true);
  assert.equal(view.log, "tail");
  assert.deepEqual(view.lead.params, { code: 22 });
  assert.equal(hcDialogView({ ...state, exitCode: null }).lead.msg, "The install script on {target} stopped without an exit code.");
});

test("logTail keeps the last lines and returns short logs whole", () => {
  assert.deepEqual(logTail(["1", "2", "3"], 2), ["2", "3"]);
  assert.deepEqual(logTail(["1", "2"], 8), ["1", "2"]);
});

const OK: HcView = { state: "ok", version: "0.1.21", path: "/usr/local/bin/hc", via: "path", installable: true, problem: null, job: null };
const MISSING: HcView = { state: "missing", version: null, path: null, via: null, installable: true, problem: null, job: null };
const ENV: HcView = {
  state: "missing",
  version: null,
  path: "/opt/hc",
  via: "env",
  installable: false,
  problem: { error: "CREW_HC points at /opt/hc, which does not exist", hint: "unset CREW_HC" },
  job: null,
};
const job = (over: Partial<HcJob>): HcJob => ({
  purpose: "install",
  phase: "running",
  log: ["a"],
  exitCode: null,
  version: null,
  problem: null,
  ...over,
});
const CLOSED = { dialog: null, following: false };

test("a job maps to installing, done and failed with the serve's reason", () => {
  assert.deepEqual(jobState(job({}), WSL), { step: "installing", target: WSL, purpose: "install", log: ["a"] });
  assert.deepEqual(jobState(job({ purpose: "update", phase: "done", exitCode: 0, version: "0.1.23" }), WSL), {
    step: "done",
    target: WSL,
    purpose: "update",
    version: "0.1.23",
  });
  const warn = { error: "hc.exe still runs the old build", hint: "delete hc.exe" };
  assert.deepEqual(jobState(job({ phase: "done", version: "0.1.23", problem: warn }), WINDOWS), {
    step: "done",
    target: WINDOWS,
    purpose: "install",
    version: "0.1.23",
    problem: { kind: "serve", ...warn },
  });
  const why = { error: "the install script finished but hc was not found", hint: "set CREW_HC" };
  assert.deepEqual(jobState(job({ phase: "failed", exitCode: 0, problem: why }), LOCAL), {
    step: "failed",
    target: LOCAL,
    purpose: "install",
    exitCode: 0,
    log: ["a"],
    problem: { kind: "serve", ...why },
  });
});

test("failed with a reason says the reason instead of the exit code", () => {
  const state: HcInstallState = {
    step: "failed",
    target: LOCAL,
    purpose: "install",
    exitCode: 0,
    log: [],
    problem: { kind: "serve", error: "e", hint: "h" },
  };
  assert.deepEqual(hcDialogView(state).lead, { msg: "The install on {target} did not succeed." });
  assert.deepEqual(ids(state), ["close", "retry*"]);
});

test("missing hc opens the install dialog only when connecting, installable and not put off", () => {
  assert.deepEqual(followView(CLOSED, MISSING, WSL, true), { dialog: { step: "missing", target: WSL }, following: false });
  // 事件、设置页打开时问到的（不是连上 serve 那一刻）不主动弹。
  assert.deepEqual(followView(CLOSED, MISSING, WSL, false), CLOSED);
  // 装好了、或不能由 crew 装（CREW_HC、别的 hc）都不弹。
  assert.deepEqual(followView(CLOSED, OK, WSL, true), CLOSED);
  assert.deepEqual(followView(CLOSED, ENV, WSL, true), CLOSED);
  assert.deepEqual(followView(CLOSED, { ...OK, state: "other", installable: false }, WSL, true), CLOSED);
  assert.deepEqual(followView(CLOSED, { ...OK, state: "broken", version: null }, WSL, true), CLOSED);
});

test("an open install dialog closes once hc works or crew cannot install it", () => {
  const open = { dialog: { step: "missing", target: WSL } as HcInstallState, following: false };
  assert.deepEqual(followView(open, OK, WSL, false), CLOSED);
  assert.deepEqual(followView(open, ENV, WSL, false), CLOSED);
  assert.deepEqual(followView(open, MISSING, WSL, false), open);
  // 从 `broken` 打开的「重装」：再问到 `broken` 时留着。
  const reinstall = { dialog: { step: "missing", target: WSL, reinstall: true } as HcInstallState, following: false };
  assert.deepEqual(followView(reinstall, { ...OK, state: "broken", version: null }, WSL, false), reinstall);
});

test("a broken hc asks to install again instead of saying it was not found", () => {
  const view = hcDialogView({ step: "missing", target: LOCAL, reinstall: true });
  assert.deepEqual(view.lead, { msg: "hc on {target} does not work. Download and install herdr-core again?" });
  assert.deepEqual(ids({ step: "missing", target: LOCAL, reinstall: true }), ["later", "install*"]);
});

test("without installable there is no install or update button", () => {
  assert.equal(sectionAction(installedOf(ENV, LOCAL)), null);
  assert.equal(sectionAction(installedOf({ ...OK, state: "other", installable: false }, LOCAL)), null);
  assert.equal(sectionAction(installedOf(OK, LOCAL)), "check");
  assert.equal(sectionAction(installedOf(MISSING, LOCAL)), "install");
  assert.equal(sectionAction(installedOf({ ...OK, state: "broken", version: null }, LOCAL)), "install");
  assert.deepEqual(installedOf(ENV, LOCAL).problem, { kind: "serve", error: ENV.problem?.error, hint: "unset CREW_HC" });
});

test("the dialog follows the job until it is closed and picks up a running one", () => {
  const following = { dialog: { step: "installing", target: WSL, purpose: "install", log: [] } as HcInstallState, following: true };
  const done = followView(following, { ...OK, job: job({ phase: "done", version: "0.1.23" }) }, WSL, true);
  assert.equal(done.dialog?.step, "done");
  assert.equal(done.following, true);
  // 页面重载时任务已在跑：接着显示进度。
  assert.deepEqual(followView(CLOSED, { ...MISSING, job: job({}) }, WSL, false), {
    dialog: { step: "installing", target: WSL, purpose: "install", log: ["a"] },
    following: true,
  });
  // 没在跟、任务早已结束：不因为旧任务弹窗。
  assert.deepEqual(followView(CLOSED, { ...OK, job: job({ phase: "done" }) }, WSL, false), CLOSED);
});

test("a serve restart during the install turns into a failure", () => {
  const running = { dialog: { step: "installing", target: WSL, purpose: "update", log: ["x"] } as HcInstallState, following: true };
  assert.deepEqual(followView(running, OK, WSL, true), {
    dialog: { step: "failed", target: WSL, purpose: "update", exitCode: null, log: ["x"], problem: { kind: "page", text: SERVE_RESTARTED } },
    following: true,
  });
  // 已经结束的照旧显示。
  const finished = { dialog: { step: "done", target: WSL, purpose: "install", version: "1" } as HcInstallState, following: true };
  assert.deepEqual(followView(finished, OK, WSL, true), finished);
});

test("only a finished update restarts the terminals", () => {
  const installing = (purpose: "install" | "update"): HcInstallState => ({ step: "installing", target: WSL, purpose, log: [] });
  const done = (purpose: "install" | "update"): HcInstallState => ({ step: "done", target: WSL, purpose, version: "1" });
  assert.equal(coreRestarted(installing("update"), done("update")), true);
  assert.equal(coreRestarted(installing("install"), done("install")), false);
  assert.equal(coreRestarted(done("update"), done("update")), false);
  assert.equal(coreRestarted(installing("update"), { step: "failed", target: WSL, purpose: "update", exitCode: 1, log: [] }), false);
});

test("check for updates opens the update dialog or says it is the latest", () => {
  assert.deepEqual(checkOutcome({ current: "0.1.21", latest: "0.1.23", newer: true }, "0.1.21", WSL), {
    dialog: { step: "update", target: WSL, current: "0.1.21", latest: "0.1.23" },
    check: null,
  });
  assert.deepEqual(checkOutcome({ current: "0.1.23", latest: "0.1.23", newer: false }, "0.1.21", WSL), {
    dialog: null,
    check: { kind: "latest", version: "0.1.23" },
  });
});

test("dirOf cuts the file name off unix and windows paths", () => {
  assert.equal(dirOf("/home/u/.local/bin/hc"), "/home/u/.local/bin");
  assert.equal(dirOf("C:\\Users\\u\\AppData\\Local\\Programs\\herdr-core\\hc.exe"), "C:\\Users\\u\\AppData\\Local\\Programs\\herdr-core");
  assert.equal(dirOf("hc"), "hc");
});

test("inside a sentence the target reads in lower case without a colon", () => {
  assert.deepEqual(targetInSentence(WSL), { msg: "the WSL distribution {distro}", params: { distro: "Ubuntu" } });
  assert.deepEqual(targetInSentence(WINDOWS), { msg: "Windows" });
  assert.deepEqual(targetInSentence(LOCAL), { msg: "this computer" });
});
