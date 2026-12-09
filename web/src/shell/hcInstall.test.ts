import assert from "node:assert/strict";
import { test } from "node:test";
import {
  hcDialogView,
  hcTarget,
  installCommand,
  INSTALL_PS1,
  INSTALL_SH,
  logTail,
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
