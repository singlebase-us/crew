// mock 的 herdr-core 路由（开发专用）：在 mock 外壳的 `api` 后面假装是 crew serve 的 `/api/hc*`（PLAN §4.37.3），
// 进度像 serve 那样发 `serve-event` `{"topic":"hc"}`。页面跑的是真的安装器（`web/src/shell/hcInstaller.ts`），
// 所以截图里看到的就是正式构建的行为。不下载、不执行任何东西：日志是编的；真实脚本的输出以实测为准。
//
// 地址栏参数：
// - `mockHc=missing|ok|other|broken|env|install_dir`：hc 的状态（默认 `ok`，0.1.21，在 PATH 上）。`missing`
//   一打开就弹「安装」对话框；`other` / `env` 不能由 crew 装（没有按钮，设置页显示 serve 的 hint）；
//   `install_dir` 是装在兜底目录、不在 PATH 上。
// - `mockHcFail=1`：第一次安装 / 更新跑到最后失败（退出码 22，「重试」会成功）；`mockHcFail=nohc`：脚本退出码 0
//   却没找到 hc（serve 给原因）。
// - `mockHcHold=1`：安装吐到一半就停住不动（截「安装中」用）。
// - `mockHcLatest=same|error`：「检查更新」时已是最新 / 取清单失败（502）；默认有新版本 0.1.23。
// 装到哪里跟着 mock 外壳报的运行位置走（`install.ts`：给了 `mockBoot` 是 WSL Ubuntu，否则本机）。

import type { WireReply, WireRequest } from "../../src/api/wire.ts";

const knobs = new URLSearchParams(globalThis.location?.search ?? "");
const START = knobs.get("mockHc") ?? "ok";
const FAIL = knobs.get("mockHcFail");
const HOLD = knobs.get("mockHcHold") === "1";
const LATEST = knobs.get("mockHcLatest");
const LINE_MS = 450;
const CURRENT = "0.1.21";
const NEWEST = "0.1.23";
const BIN = "/home/you/.local/bin/hc";

interface Problem {
  error: string;
  hint: string;
}

interface Job {
  purpose: "install" | "update";
  phase: "running" | "done" | "failed";
  log: string[];
  exit_code: number | null;
  version: string | null;
  problem: Problem | null;
}

interface Status {
  state: "ok" | "missing" | "other" | "broken";
  version: string | null;
  path: string | null;
  via: "env" | "path" | "install_dir" | null;
  problem: Problem | null;
}

const INSTALL_SH = "curl -fsSL https://releases.herdr.dev/core/install.sh | sh";

function initial(): Status {
  switch (START) {
    case "missing":
      return { state: "missing", version: null, path: null, via: null, problem: null };
    case "other":
      return {
        state: "other",
        version: null,
        path: "/usr/bin/hc",
        via: "path",
        problem: {
          error: "another program named hc comes first on PATH (/usr/bin/hc)",
          hint: `install herdr-core in a terminal with ${INSTALL_SH}, then set CREW_HC to /home/you/.local/bin/herdr-core`,
        },
      };
    case "broken":
      return {
        state: "broken",
        version: null,
        path: BIN,
        via: "path",
        problem: { error: `${BIN} --version exited with code 126`, hint: "install herdr-core again, or check the file permissions" },
      };
    case "env":
      return {
        state: "missing",
        version: null,
        path: "/opt/hc/bin/hc",
        via: "env",
        problem: {
          error: "CREW_HC points at /opt/hc/bin/hc, which does not exist",
          hint: "unset CREW_HC, or point it at the hc you want crew to use",
        },
      };
    case "install_dir":
      return { state: "ok", version: CURRENT, path: BIN, via: "install_dir", problem: null };
    default:
      return { state: "ok", version: CURRENT, path: "/usr/local/bin/hc", via: "path", problem: null };
  }
}

let status = initial();
let job: Job | null = null;
let failNext = FAIL;
let emit: () => void = () => {};

/** `install.ts` 把发 `serve-event` 的办法交进来。 */
export function setHcEmitter(fn: () => void): void {
  emit = fn;
}

const installable = (): boolean => status.via !== "env" && status.state !== "other";

function view(): unknown {
  return { ...status, installable: installable(), job };
}

function json(status: number, value: unknown): WireReply {
  return { status, etag: null, contentType: "application/json", body: JSON.stringify(value) };
}

/** 编的安装脚本输出（成功）。 */
function successLog(version: string): string[] {
  return [
    "herdr-core installer",
    "platform: linux-x86_64",
    `latest version: ${version}`,
    `downloading https://releases.herdr.dev/core/${version}/hc-linux-x86_64.tar.gz`,
    "######################################################################## 100.0%",
    "verifying sha256 ... ok",
    `installing hc to ${BIN}`,
    "/home/you/.local/bin is already on PATH",
    `hc ${version} installed`,
  ];
}

/** 编的失败输出：长过对话框默认显示的末尾行数，好看「展开全部」。 */
function failureLog(version: string): string[] {
  return [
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
    "curl: (22) The requested URL returned error: 404",
    `error: could not download hc ${version} for linux-x86_64`,
  ];
}

/** 一行一行吐日志、每行发一次事件；吐完按 `fail` 落到失败或成功。 */
function run(): void {
  const purpose = status.state === "ok" ? "update" : "install";
  const fail = failNext;
  failNext = null;
  const lines = fail === "1" ? failureLog(NEWEST) : successLog(NEWEST);
  const stopAt = HOLD ? Math.ceil(lines.length / 2) : lines.length;
  const current: Job = { purpose, phase: "running", log: [], exit_code: null, version: null, problem: null };
  job = current;
  let shown = 0;
  const tick = () => {
    if (shown < stopAt) {
      shown += 1;
      current.log = lines.slice(0, shown);
      emit();
      setTimeout(tick, LINE_MS);
      return;
    }
    if (HOLD) return;
    if (fail === "1") {
      Object.assign(current, { phase: "failed", exit_code: 22 });
    } else if (fail === "nohc") {
      Object.assign(current, {
        phase: "failed",
        exit_code: 0,
        problem: {
          error: "the install script finished but hc was not found",
          hint: "hc should be in /home/you/.local/bin; if it is somewhere else, set CREW_HC to its path",
        },
      });
    } else {
      status = { state: "ok", version: NEWEST, path: status.path ?? BIN, via: status.via ?? "install_dir", problem: null };
      Object.assign(current, { phase: "done", exit_code: 0, version: NEWEST });
    }
    emit();
  };
  setTimeout(tick, LINE_MS);
}

/** `/api/hc*` 归这里；别的路径返回 `null`，交给 `backend.ts`。 */
export function handleHc(request: WireRequest): WireReply | null {
  const path = request.path.split("?")[0];
  if (request.method === "GET" && path === "/api/hc") return json(200, view());
  if (request.method === "GET" && path === "/api/hc/latest") {
    if (LATEST === "error") {
      return json(502, {
        error: "cannot fetch https://releases.herdr.dev/core/latest.json: curl exited with code 6",
        hint: "check the network or proxy, then try again",
      });
    }
    const current = status.state === "ok" ? status.version : null;
    const latest = LATEST === "same" && current !== null ? current : NEWEST;
    return json(200, { current, latest, newer: current === null || current !== latest });
  }
  if (request.method === "POST" && path === "/api/hc/install") {
    if (job?.phase === "running") {
      return json(409, { error: "an install is already running", hint: "an install is already running; wait for it to finish" });
    }
    if (!installable()) {
      return json(409, { error: "crew cannot install hc here", hint: status.problem?.hint ?? "" });
    }
    run();
    return json(202, view());
  }
  return null;
}
