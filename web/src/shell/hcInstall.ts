// 安装 / 更新 herdr-core（hc）的对话框：状态是纯数据，状态 → 文案与按钮是纯函数（`hcInstall.test.ts`）。
//
// 现在只有界面 demo（用户 2026-12-09）：状态由 mock 的安装器（`web/dev/mock/hc.ts`）给，真实的检测与安装
// （外壳还是 serve 跑命令、版本从哪查）之后另出设计；到时只换 `HcInstaller` 的实现，界面不动。
//
// 安装命令是从网上下载脚本再执行，所以对话框把将要执行的那条命令原样给用户看（用户 2026-12-09 指定的两条）。

import type { Msg, Params } from "../i18n/core.ts";
import type { RunLocation } from "../api/desktop.ts";

/** 装到哪里：运行位置是 WSL 就装进那个发行版；Windows 本机装到 Windows；Linux / macOS 本机装到本机。 */
export type HcTarget = { kind: "wsl"; distro: string } | { kind: "windows" } | { kind: "local" };

/** 为什么要装：启动时没找到 hc，还是用户要更新。 */
export type HcPurpose = "install" | "update";

/** 对话框的一个状态；`null`（不在这个类型里）表示对话框没开。 */
export type HcInstallState =
  | { step: "missing"; target: HcTarget }
  | { step: "update"; target: HcTarget; current: string; latest: string }
  | { step: "installing"; target: HcTarget; purpose: HcPurpose; log: readonly string[] }
  | { step: "done"; target: HcTarget; purpose: HcPurpose; version: string }
  | { step: "failed"; target: HcTarget; purpose: HcPurpose; exitCode: number | null; log: readonly string[] };

/** 设置页那一节要的：装了哪个版本（没装为 `null`）、装在哪。 */
export interface HcInstalled {
  version: string | null;
  target: HcTarget;
}

/** 安装器的一次快照；同一状态下返回同一个对象（给 `useSyncExternalStore`）。 */
export interface HcSnapshot {
  dialog: HcInstallState | null;
  installed: HcInstalled;
}

/** 页面与安装器之间的接口：现在只有 mock 实现，以后换成经外壳的真实现。 */
export interface HcInstaller {
  snapshot(): HcSnapshot;
  subscribe(listener: () => void): () => void;
  /** 「下载并安装」「更新」「重试」：按当前状态开始跑安装命令。 */
  start(): void;
  /** 「稍后」「关闭」「完成」：关掉对话框。安装中不可调用。 */
  dismiss(): void;
  /** 设置页「检查更新」（没装时是「安装」）：打开对应的对话框。 */
  check(): void;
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
  /** 说明；其中的 `{target}` 由界面填 `targetName` 翻译后的名字（名字要先过一遍翻译）。 */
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
        lead: { msg: "crew runs terminals through herdr-core (hc), and hc was not found. Download and install it now?" },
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
        lead:
          state.exitCode === null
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

