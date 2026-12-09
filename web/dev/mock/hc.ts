// mock 的 herdr-core 安装器（开发专用，界面 demo，用户 2026-12-09）：实现 `web/src/shell/hcInstall.ts` 的
// `HcInstaller`，挂在 `globalThis.__CREW_MOCK_HC__` 上，页面只在开发构建里认它（`shell/hcInstaller.ts`）。
// 不下载、不执行任何东西：日志是编的，只为让界面的每个状态都能看到；真实脚本的输出长什么样以实测为准。
//
// 地址栏参数：
// - `mockHc=missing|update|installing|done|failed`：一打开就是这个状态的对话框；不给就不弹，
//   设置页的 herdr-core 一节照样在（当前版本 0.1.21）。`installing` 吐到一半就停住不动（截图用）；
//   从「下载并安装」「更新」「重试」进去的会跑完并成功。
// - `mockLoc=wsl|windows|local`：装到哪里（WSL 时发行版是 Ubuntu），决定显示哪条命令和日志；不给就跟 mock 的
//   运行位置走（给了 `mockBoot` 是 WSL，否则本机：页面在 Windows 上是 Windows，其余是本机）。
// - `mockHcFail=1`：点「下载并安装」「更新」后跑到最后失败（「重试」仍会成功）。

import { hcTarget, type HcInstaller, type HcInstallState, type HcPurpose, type HcSnapshot, type HcTarget } from "../../src/shell/hcInstall.ts";

const knobs = new URLSearchParams(globalThis.location?.search ?? "");
const STEP = knobs.get("mockHc");
const LOC = knobs.get("mockLoc");
const FAIL_FIRST = knobs.get("mockHcFail") === "1";
const LINE_MS = 450;

/** 不给 `mockLoc` 时跟 mock 外壳报的运行位置走（`install.ts`：给了 `mockBoot` 是 WSL Ubuntu，否则本机）。 */
const NATIVE = hcTarget({ kind: "native" }, /^Win/.test(globalThis.navigator?.platform ?? ""));
const TARGET: HcTarget =
  LOC === "windows"
    ? { kind: "windows" }
    : LOC === "local"
      ? { kind: "local" }
      : LOC === "wsl" || knobs.get("mockBoot") !== null
        ? { kind: "wsl", distro: "Ubuntu" }
        : NATIVE;
const CURRENT = "0.1.21";

/** 编的安装脚本输出（成功）。 */
function successLog(version: string): string[] {
  if (TARGET.kind === "windows") {
    return [
      "herdr-core installer (PowerShell)",
      "platform: windows-x86_64",
      `latest version: ${version}`,
      `downloading https://releases.herdr.dev/core/${version}/hc-windows-x86_64.zip`,
      "verifying sha256 ... ok",
      "extracting to C:\\Users\\you\\AppData\\Local\\herdr\\bin",
      "adding C:\\Users\\you\\AppData\\Local\\herdr\\bin to the user PATH",
      `hc ${version} installed`,
    ];
  }
  const platform = TARGET.kind === "local" && /Mac/.test(globalThis.navigator?.platform ?? "") ? "macos-aarch64" : "linux-x86_64";
  return [
    "herdr-core installer",
    `platform: ${platform}`,
    `latest version: ${version}`,
    `downloading https://releases.herdr.dev/core/${version}/hc-${platform}.tar.gz`,
    "######################################################################## 100.0%",
    "verifying sha256 ... ok",
    "installing hc to /home/you/.local/bin/hc",
    "/home/you/.local/bin is already on PATH",
    `hc ${version} installed`,
  ];
}

/** 编的安装脚本输出（失败）与退出码：长过对话框默认显示的末尾行数，好看「展开全部」。 */
function failureLog(version: string): { log: string[]; exitCode: number } {
  const head = [
    "herdr-core installer",
    "checking for curl ... /usr/bin/curl",
    "checking for tar ... /usr/bin/tar",
    "checking for sha256sum ... /usr/bin/sha256sum",
    "platform: linux-x86_64",
    `latest version: ${version}`,
    "install directory: /home/you/.local/bin",
    `downloading https://releases.herdr.dev/core/${version}/hc-linux-x86_64.tar.gz`,
    "retrying in 1 s (attempt 2 of 3)",
    "retrying in 2 s (attempt 3 of 3)",
  ];
  if (TARGET.kind === "windows") {
    return {
      exitCode: 1,
      log: [
        "herdr-core installer (PowerShell)",
        "platform: windows-x86_64",
        `latest version: ${version}`,
        `downloading https://releases.herdr.dev/core/${version}/hc-windows-x86_64.zip`,
        "retrying in 1 s (attempt 2 of 3)",
        "retrying in 2 s (attempt 3 of 3)",
        "Invoke-WebRequest : The remote server returned an error: (404) Not Found.",
        "At line:42 char:5",
        "+     Invoke-WebRequest -Uri $url -OutFile $zip",
        "+     ~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~",
        "    + CategoryInfo          : InvalidOperation: (System.Net.HttpWebRequest:HttpWebRequest) [Invoke-WebRequest], WebException",
        `error: could not download hc ${version} for windows-x86_64`,
      ],
    };
  }
  return {
    exitCode: 22,
    log: [...head, "curl: (22) The requested URL returned error: 404", `error: could not download hc ${version} for linux-x86_64`],
  };
}

/** 下一个「新版本」：0.1.21 → 0.1.23，之后每次加一（装完再查更新也有东西看）。 */
function nextVersion(version: string): string {
  const parts = version.split(".").map(Number);
  const patch = (parts[2] ?? 0) + (version === CURRENT ? 2 : 1);
  return `${parts[0] ?? 0}.${parts[1] ?? 0}.${patch}`;
}

// 「没装」系列（启动时没找到 hc 进来的）一开始没有版本。
let installed: string | null = STEP === "missing" || STEP === "installing" || STEP === "failed" ? null : CURRENT;
let snap: HcSnapshot = { dialog: null, installed: { version: installed, target: TARGET } };
const listeners = new Set<() => void>();
let timer: ReturnType<typeof setTimeout> | null = null;

function set(dialog: HcInstallState | null): void {
  snap = { dialog, installed: { version: installed, target: TARGET } };
  for (const listener of listeners) listener();
}

/** 要装的版本。 */
function wanted(): string {
  return installed === null ? nextVersion(CURRENT) : nextVersion(installed);
}

/** 一行一行吐日志；`hold` 吐到一半停住；吐完按 `fail` 落到失败或成功。 */
function run(purpose: HcPurpose, version: string, fail: boolean, hold: boolean): void {
  if (timer !== null) clearTimeout(timer);
  const failure = failureLog(version);
  const lines = fail ? failure.log : successLog(version);
  const stopAt = hold ? Math.ceil(lines.length / 2) : lines.length;
  let shown = 0;
  set({ step: "installing", target: TARGET, purpose, log: [] });
  const tick = () => {
    if (shown < stopAt) {
      shown += 1;
      set({ step: "installing", target: TARGET, purpose, log: lines.slice(0, shown) });
      timer = setTimeout(tick, LINE_MS);
      return;
    }
    timer = null;
    if (hold) return;
    if (fail) {
      set({ step: "failed", target: TARGET, purpose, exitCode: failure.exitCode, log: lines });
      return;
    }
    installed = version;
    set({ step: "done", target: TARGET, purpose, version });
  };
  timer = setTimeout(tick, LINE_MS);
}

let failNext = FAIL_FIRST;

const installer: HcInstaller = {
  snapshot: () => snap,
  subscribe: (listener) => {
    listeners.add(listener);
    return () => listeners.delete(listener);
  },
  start: () => {
    const dialog = snap.dialog;
    if (dialog === null || dialog.step === "installing") return;
    const purpose: HcPurpose = dialog.step === "missing" ? "install" : dialog.step === "update" ? "update" : dialog.purpose;
    // 「重试」总是成功：失败页看过了，再点一次就该看到成功。
    const fail = dialog.step === "failed" ? false : failNext;
    failNext = false;
    run(purpose, dialog.step === "update" ? dialog.latest : wanted(), fail, false);
  },
  dismiss: () => {
    if (snap.dialog?.step === "installing") return;
    set(null);
  },
  check: () => {
    if (snap.dialog !== null) return;
    set(
      installed === null
        ? { step: "missing", target: TARGET }
        : { step: "update", target: TARGET, current: installed, latest: nextVersion(installed) },
    );
  },
};

switch (STEP) {
  case "missing":
    set({ step: "missing", target: TARGET });
    break;
  case "update":
    set({ step: "update", target: TARGET, current: CURRENT, latest: nextVersion(CURRENT) });
    break;
  case "installing":
    run("install", nextVersion(CURRENT), false, true);
    break;
  case "done":
    installed = nextVersion(CURRENT);
    set({ step: "done", target: TARGET, purpose: "install", version: installed });
    break;
  case "failed": {
    const failure = failureLog(nextVersion(CURRENT));
    set({ step: "failed", target: TARGET, purpose: "install", exitCode: failure.exitCode, log: failure.log });
    break;
  }
  default:
    break;
}

(globalThis as { __CREW_MOCK_HC__?: HcInstaller }).__CREW_MOCK_HC__ = installer;
