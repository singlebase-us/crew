// 安装 / 更新 herdr-core（hc）的对话框：状态是纯数据，状态 → 文案与按钮、serve 的回复 → 状态都是纯函数
// （`hcInstall.test.ts`）。真实现（`hcInstaller.ts`）经 `/api/hc*` 问 crew serve（PLAN §4.37.4，ADR 0007）。
//
// 安装命令是从网上下载脚本再执行，所以对话框把将要执行的那条命令原样给用户看（用户 2026-12-09 指定的两条）；
// 这两个常量与 serve 执行的那份逐字相同，由 `arch_tests::page_shows_the_commands_serve_runs` 检查，
// 写法只能是 `export const INSTALL_(SH|PS1) = <单行字符串字面量>;`。

import type { Msg, Params } from "../i18n/core.ts";
import type { RunLocation } from "../api/desktop.ts";
import type { HcJob, HcLatest, HcState, HcVia, HcView } from "../api/hc.ts";

/** 装到哪里：运行位置是 WSL 就装进那个发行版；Windows 本机装到 Windows；Linux / macOS 本机装到本机。 */
export type HcTarget = { kind: "wsl"; distro: string } | { kind: "windows" } | { kind: "local" };

/** 为什么要装：启动时没找到 hc，还是用户要更新。 */
export type HcPurpose = "install" | "update";

/**
 * 要给用户看的问题：`page` 是页面自己的说法（进词典）；`serve` 是 serve 给的 `{error, hint}`（英文原样）；
 * `request` 是请求本身失败（连不上、非 2xx），渲染时交给 `explain`，切语言跟着变。
 */
export type HcProblem =
  | { kind: "page"; text: Text }
  | { kind: "serve"; error: string; hint: string }
  | { kind: "request"; err: unknown };

/** 对话框的一个状态；`null`（不在这个类型里）表示对话框没开。 */
export type HcInstallState =
  /** `reinstall`：找到了 hc 却跑不起来（`broken`），从设置页「安装…」进来，说「重装」而不是「没找到」。 */
  | { step: "missing"; target: HcTarget; reinstall?: true }
  | { step: "update"; target: HcTarget; current: string; latest: string }
  | { step: "installing"; target: HcTarget; purpose: HcPurpose; log: readonly string[] }
  /** `problem`：成功但要提醒（Windows 上 `hc.exe` 硬链接还指着旧文件）。 */
  | { step: "done"; target: HcTarget; purpose: HcPurpose; version: string; problem?: HcProblem }
  /** `problem`：退出码说明不了的原因（退出码 0 却没找到 hc、超时、serve 重启、请求被拒）。 */
  | { step: "failed"; target: HcTarget; purpose: HcPurpose; exitCode: number | null; log: readonly string[]; problem?: HcProblem };

/** 设置页那一节要的：状态、版本（没装为 `null`）、装在哪、怎么找到的、能不能由 crew 装。 */
export interface HcInstalled {
  state: HcState;
  version: string | null;
  target: HcTarget;
  via: HcVia | null;
  /** 找到的 hc 的绝对路径；`via == install_dir` 时设置页据此说「装在哪个目录」。 */
  path: string | null;
  /** 为假时不给「安装 / 更新」按钮，只显示 `problem`（`CREW_HC` 有值、PATH 上的 hc 是别的程序）。 */
  installable: boolean;
  problem: HcProblem | null;
}

/** 设置页「检查更新」的结果，就地显示一行；查到新版本时直接开对话框，这里回到 `null`。 */
export type HcCheck = null | { kind: "checking" } | { kind: "latest"; version: string } | { kind: "error"; problem: HcProblem };

/** 安装器的一次快照；同一状态下返回同一个对象（给 `useSyncExternalStore`）。 */
export interface HcSnapshot {
  dialog: HcInstallState | null;
  /** 还没问到（serve 没连上、第一次请求没回来）时为 `null`。 */
  installed: HcInstalled | null;
  check: HcCheck;
  /** 最近一次 `GET /api/hc` 失败的原因；成功后清掉。 */
  loadError: HcProblem | null;
}

/** 页面与安装器之间的接口：正式构建是经 `/api/hc*` 的真实现（`hcInstaller.ts`）。 */
export interface HcInstaller {
  snapshot(): HcSnapshot;
  subscribe(listener: () => void): () => void;
  /** 「下载并安装」「更新」「重试」：按当前状态开始跑安装命令。 */
  start(): void;
  /** 「稍后」「关闭」「完成」：关掉对话框。安装中不可调用。 */
  dismiss(): void;
  /** 设置页「检查更新」（没装时是「安装」）：打开对应的对话框，或就地显示结果。 */
  check(): void;
  /** 重新问一次状态（设置页打开时：用户可能在终端里自己装过）。 */
  refresh(): void;
}

export const INSTALL_SH = "curl -fsSL https://releases.herdr.dev/core/install.sh | sh";
export const INSTALL_PS1 = 'powershell -c "irm https://releases.herdr.dev/core/install.ps1 | iex"';

/** 将要执行的那条命令：Windows 本机用 PowerShell 那条，其余（WSL、Linux、macOS）用 sh 那条。 */
export function installCommand(target: HcTarget): string {
  return target.kind === "windows" ? INSTALL_PS1 : INSTALL_SH;
}

/** 由运行位置与平台推出装到哪里：WSL 运行位置装进发行版；本机时看页面跑在不是 Windows 上。 */
export function hcTarget(location: RunLocation, windows: boolean): HcTarget {
  if (location.kind === "wsl") return { kind: "wsl", distro: location.distro };
  return windows ? { kind: "windows" } : { kind: "local" };
}

export interface Text {
  msg: Msg;
  params?: Params;
}

/** 装到哪里的名字（对话框与设置页共用）。 */
export function targetName(target: HcTarget): Text {
  switch (target.kind) {
    case "wsl":
      return { msg: "WSL: {distro}", params: { distro: target.distro } };
    case "windows":
      return { msg: "Windows" };
    case "local":
      return { msg: "This computer" };
  }
}

/**
 * 放在句子中间的名字（说明里的 `{target}`）：`targetName` 是单列的标签（「This computer」首字母大写、
 * 「WSL: Ubuntu」带冒号），嵌进句子里读不通。
 */
export function targetInSentence(target: HcTarget): Text {
  switch (target.kind) {
    case "wsl":
      return { msg: "the WSL distribution {distro}", params: { distro: target.distro } };
    case "windows":
      return { msg: "Windows" };
    case "local":
      return { msg: "this computer" };
  }
}

/** 自己装时去哪个终端跑命令。 */
export function manualWhere(target: HcTarget): Text {
  switch (target.kind) {
    case "wsl":
      return { msg: "Prefer to install it yourself? Copy the command and run it in a {distro} terminal.", params: { distro: target.distro } };
    case "windows":
      return { msg: "Prefer to install it yourself? Copy the command and run it in PowerShell." };
    case "local":
      return { msg: "Prefer to install it yourself? Copy the command and run it in a terminal." };
  }
}

export type HcAction = "install" | "update" | "retry" | "later" | "close" | "done";

/** 按钮文字。 */
export const ACTION_LABEL: Readonly<Record<HcAction, Msg>> = {
  install: "Download and install",
  update: "Update",
  retry: "Retry",
  later: "Later",
  close: "Close",
  done: "Finish",
};

export interface HcDialogView {
  title: Text;
  /** 说明；其中的 `{target}` 由界面填 `targetInSentence` 翻译后的名字（名字要先过一遍翻译）。 */
  lead: Text;
  /** 显示「将要执行 / 正在执行的命令」块，以及能否复制。 */
  command: "copyable" | "running" | "none";
  /** 日志区：`live` 安装中滚动输出；`tail` 失败时只给末尾、可展开全部；`none` 不显示。 */
  log: "live" | "tail" | "none";
  /** 底部按钮，从左到右；`primary` 至多一个，放最右。 */
  actions: readonly { id: HcAction; primary: boolean }[];
  /** 「复制命令（手动安装）」按钮（失败时放在底部，其余状态在命令块旁）。 */
  copyAction: boolean;
  /** 能否用 Esc / 「稍后」关掉：安装中不能（脚本跑到一半关掉对话框，用户不知道装没装好）。 */
  closable: boolean;
}

/** 失败时默认显示日志的最后几行。 */
export const LOG_TAIL_LINES = 8;

/** 日志末尾 `n` 行；整份不超过 `n` 行时就是整份。 */
export function logTail(log: readonly string[], n: number = LOG_TAIL_LINES): readonly string[] {
  return log.length <= n ? log : log.slice(log.length - n);
}

/** 状态 → 标题、说明、命令块、日志区与按钮。 */
export function hcDialogView(state: HcInstallState): HcDialogView {
  switch (state.step) {
    case "missing":
      return {
        title: { msg: "Install herdr-core" },
        lead:
          state.reinstall === true
            ? { msg: "hc on {target} does not work. Download and install herdr-core again?" }
            : { msg: "crew runs terminals through herdr-core (hc), and hc was not found. Download and install it now?" },
        command: "copyable",
        log: "none",
        actions: [
          { id: "later", primary: false },
          { id: "install", primary: true },
        ],
        copyAction: false,
        closable: true,
      };
    case "update":
      return {
        title: { msg: "Update herdr-core" },
        lead: { msg: "A new version of herdr-core (hc) is available." },
        command: "copyable",
        log: "none",
        actions: [
          { id: "later", primary: false },
          { id: "update", primary: true },
        ],
        copyAction: false,
        closable: true,
      };
    case "installing":
      return {
        title: { msg: state.purpose === "update" ? "Updating herdr-core…" : "Installing herdr-core…" },
        lead: { msg: "Running the install script on {target}. This window stays open until it finishes." },
        command: "running",
        log: "live",
        actions: [],
        copyAction: false,
        closable: false,
      };
    case "done":
      return {
        title: { msg: state.purpose === "update" ? "herdr-core updated" : "herdr-core installed" },
        lead: { msg: "herdr-core {version} is installed on {target}.", params: { version: state.version } },
        command: "none",
        log: "none",
        actions: [{ id: "done", primary: true }],
        copyAction: false,
        closable: true,
      };
    case "failed":
      return {
        title: { msg: state.purpose === "update" ? "Update failed" : "Installation failed" },
        // 有原因时说原因（对话框在说明下面另起一行），不说「退出码 0」这种让人看不懂的话。
        lead:
          state.problem !== undefined
            ? { msg: "The install on {target} did not succeed." }
            : state.exitCode === null
              ? { msg: "The install script on {target} stopped without an exit code." }
              : { msg: "The install script on {target} exited with code {code}.", params: { code: state.exitCode } },
        command: "none",
        log: "tail",
        actions: [
          { id: "close", primary: false },
          { id: "retry", primary: true },
        ],
        copyAction: true,
        closable: true,
      };
  }
}


// ---- serve 的回复 → 界面状态（PLAN §4.37.4） ----

/**
 * 安装中 serve 重启了：新的 serve 不知道这个任务（脚本照样在跑），页面转成失败。装没装好看失败页上的
 * 「当前版本」那一行（Commander 2026-12-09：失败页直接显示当前版本，文案不再说「看下面」）。
 */
export const SERVE_RESTARTED: Text = {
  msg: "crew serve restarted during the install, so its outcome is unknown; retry if needed",
};

function serveProblem(problem: { error: string; hint: string } | null): HcProblem | null {
  return problem === null ? null : { kind: "serve", error: problem.error, hint: problem.hint };
}

/** `GET /api/hc` → 设置页那一节。 */
export function installedOf(view: HcView, target: HcTarget): HcInstalled {
  return {
    state: view.state,
    version: view.version,
    target,
    via: view.via,
    path: view.path,
    installable: view.installable,
    problem: serveProblem(view.problem),
  };
}

/** hc 所在的目录（路径去掉最后一段；Windows 路径按 `\` 切）。 */
export function dirOf(path: string): string {
  const cut = Math.max(path.lastIndexOf("/"), path.lastIndexOf("\\"));
  return cut <= 0 ? path : path.slice(0, cut);
}

/** `job` → 对话框：跑着是 `installing`，结束是 `done` / `failed`。 */
export function jobState(job: HcJob, target: HcTarget): HcInstallState {
  const purpose = job.purpose;
  const problem = serveProblem(job.problem);
  switch (job.phase) {
    case "running":
      return { step: "installing", target, purpose, log: job.log };
    case "done":
      return problem === null
        ? { step: "done", target, purpose, version: job.version ?? "" }
        : { step: "done", target, purpose, version: job.version ?? "", problem };
    case "failed":
      return problem === null
        ? { step: "failed", target, purpose, exitCode: job.exitCode, log: job.log }
        : { step: "failed", target, purpose, exitCode: job.exitCode, log: job.log, problem };
  }
}

/** 对话框跟着谁走：`following` 为真时对话框照 `job` 画（点了安装、或打开时任务已在跑），直到用户关掉。 */
export interface Follow {
  dialog: HcInstallState | null;
  following: boolean;
}

/**
 * 新问到一份 `HcView` 之后对话框怎么变。`offerMissing`：这次是连上 serve 时问的（启动、`backend-restarted`），
 * 并且本次运行没点过「稍后」——只有这时才因为「没找到 hc」主动弹窗（用户 2026-12-09：不自动检查更新）。
 */
export function followView(prev: Follow, view: HcView, target: HcTarget, offerMissing: boolean): Follow {
  if (prev.following) {
    if (view.job !== null) return { dialog: jobState(view.job, target), following: true };
    // 跟着的任务不见了：serve 重启过（`job` 只记这个 serve 进程的）。还在跑的转成失败，已结束的照旧。
    if (prev.dialog?.step === "installing") {
      const { purpose, log } = prev.dialog;
      return { dialog: { step: "failed", target, purpose, exitCode: null, log, problem: { kind: "page", text: SERVE_RESTARTED } }, following: true };
    }
    return prev;
  }
  // 打开页面时任务已经在跑（页面重载）：接着显示进度，安装中不能关。
  if (view.job?.phase === "running") return { dialog: jobState(view.job, target), following: true };
  if (prev.dialog === null) {
    return offerMissing && view.state === "missing" && view.installable
      ? { dialog: { step: "missing", target }, following: false }
      : prev;
  }
  // 「没找到 / 重装」开着时用户在终端里自己装好了（或不再能由 crew 装）：问题已经不在，收起来。
  // 只看 `ok`：从 `broken` 打开的「重装」，再问到 `broken` 时要留着。
  if (prev.dialog.step === "missing" && (view.state === "ok" || !view.installable)) return { dialog: null, following: false };
  return prev;
}

/** 这一步是不是刚更新成功：hc core 由脚本重启过，终端要立即重连、左栏与协作图重取。 */
export function coreRestarted(prev: HcInstallState | null, next: HcInstallState | null): boolean {
  return prev?.step === "installing" && next?.step === "done" && next.purpose === "update";
}

/** 「检查更新」的结果：有新版本开 `update` 对话框，否则就地一行「已是最新」。 */
export function checkOutcome(latest: HcLatest, current: string, target: HcTarget): { dialog: HcInstallState | null; check: HcCheck } {
  if (latest.newer) return { dialog: { step: "update", target, current: latest.current ?? current, latest: latest.latest }, check: null };
  return { dialog: null, check: { kind: "latest", version: latest.current ?? current } };
}

/** 设置页按钮：不能由 crew 装时没有；没装好（不是 `ok`）时是「安装…」（重装），装好了是「检查更新」。 */
export function sectionAction(installed: HcInstalled): "install" | "check" | null {
  if (!installed.installable) return null;
  return installed.state === "ok" ? "check" : "install";
}
