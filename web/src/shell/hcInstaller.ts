// 页面从哪拿 herdr-core 的安装器（`hcInstall.ts` 的 `HcInstaller`，PLAN §4.37.4）：在 crew app 里（有 IPC）
// 是经 `/api/hc*` 问 crew serve 的真实现；不在 app 里（单测、浏览器直接打开）为 `null`，对话框与设置页那一节都不出现。
// 开发时的 mock 外壳（`web/dev/mock/install.ts`）也算在 app 里：它在 `/api/hc*` 后面放了一份假的 serve（`web/dev/mock/hc.ts`），
// 页面跑的是同一份真实现。
//
// 什么时候问：连上 serve 时（启动、失败后又连上、`backend-restarted`）问一次，只有这时才因为「没找到 hc」弹窗；
// 收到 `topic: "hc"` 的事件、设置页打开时再问。不轮询，不自动检查新版本（用户 2026-12-09）。

import { useSyncExternalStore } from "react";
import { getBackend, desktop, onBackendRestarted, onBackendState, onServeEvent } from "../api/desktop.ts";
import { HttpError } from "../api/client.ts";
import { announceHcCoreRestarted, getHc, getHcLatest, installHc, type HcView } from "../api/hc.ts";
import { inShell } from "../api/ipc.ts";
import {
  checkOutcome,
  coreRestarted,
  followView,
  hcTarget,
  installedOf,
  type Follow,
  type HcCheck,
  type HcInstallState,
  type HcInstaller,
  type HcProblem,
  type HcSnapshot,
  type HcTarget,
} from "./hcInstall.ts";

/** 装到哪里：运行位置在 WSL 是那个发行版；本机看页面是不是跑在 Windows 上。 */
function currentTarget(): HcTarget {
  const location = desktop()?.location ?? { kind: "native" };
  return hcTarget(location, typeof navigator !== "undefined" && /^Win/.test(navigator.platform));
}

class LiveInstaller implements HcInstaller {
  private snap: HcSnapshot = { dialog: null, installed: null, check: null, loadError: null };
  private following = false;
  /** 本次运行点过「稍后」：不再因为「没找到 hc」主动弹窗（不写 app.toml，下次启动再问）。 */
  private later = false;
  /** 只认最后发出的 `GET /api/hc`：事件连着来时回复可能乱序。 */
  private asked = 0;
  /**
   * `POST /api/hc/install` 在途（serve 先查一次状态，最长 5 秒）：这期间问到的状态可能还没有这个任务，
   * 一律不用；POST 回来后再补问一次，由最新的那次定（评审 P2-1）。
   */
  private posting = false;
  private ready = false;
  private readonly listeners = new Set<() => void>();
  private wired = false;

  snapshot = (): HcSnapshot => this.snap;

  subscribe = (listener: () => void): (() => void) => {
    this.listeners.add(listener);
    this.wire();
    return () => {
      this.listeners.delete(listener);
    };
  };

  /** 第一次有人订阅时接上外壳的事件；安装器与页面同寿，不退订。 */
  private wire(): void {
    if (this.wired) return;
    this.wired = true;
    const askBackend = () => {
      void getBackend().then((state) => {
        const wasReady = this.ready;
        this.ready = state.phase === "ready";
        if (this.ready && !wasReady) this.load(true);
      });
    };
    onBackendState(askBackend);
    onBackendRestarted(() => this.load(true));
    onServeEvent(
      (event) => {
        if (event.topic === "hc") this.load(false);
      },
      // 订阅生效之前的进度没有事件：连着时补问一次。
      () => {
        if (this.ready) this.load(false);
      },
    );
    askBackend();
  }

  private set(next: Partial<HcSnapshot>): void {
    const prev = this.snap.dialog;
    this.snap = { ...this.snap, ...next };
    if (coreRestarted(prev, this.snap.dialog)) announceHcCoreRestarted();
    for (const listener of [...this.listeners]) listener();
  }

  private apply(view: HcView, connected: boolean): void {
    const target = currentTarget();
    const follow: Follow = followView(
      { dialog: this.snap.dialog, following: this.following },
      view,
      target,
      connected && !this.later,
    );
    this.following = follow.following;
    this.set({ dialog: follow.dialog, installed: installedOf(view, target), loadError: null });
  }

  /** `connected`：这次是因为连上 serve 才问的（只有这时才会因为「没找到」弹窗）。 */
  private load(connected: boolean): void {
    const mine = ++this.asked;
    getHc().then(
      (view) => {
        if (mine === this.asked && !this.posting) this.apply(view, connected);
      },
      (err: unknown) => {
        if (mine !== this.asked || this.posting) return;
        console.warn("crew: GET /api/hc failed", err);
        this.set({ loadError: { kind: "request", err } });
      },
    );
  }

  refresh = (): void => this.load(false);

  start = (): void => {
    const dialog = this.snap.dialog;
    if (dialog === null || dialog.step === "installing" || dialog.step === "done") return;
    const target = currentTarget();
    const purpose = dialog.step === "missing" ? "install" : dialog.step === "update" ? "update" : dialog.purpose;
    // 先画「安装中」：POST 要等 serve 先查一次状态（最长 5 秒），按钮不能这时还在。
    this.following = true;
    this.set({ dialog: { step: "installing", target, purpose, log: [] }, check: null });
    this.posting = true;
    const fail = (problem: HcProblem) => {
      this.following = false;
      this.set({ dialog: { step: "failed", target, purpose, exitCode: null, log: [], problem } });
    };
    installHc().then(
      (view) => {
        this.posting = false;
        this.apply(view, false);
        // POST 的回复可能比任务的进度旧（事件触发的 GET 在途时被丢掉了）：补问一次。
        this.load(false);
      },
      (err: unknown) => {
        this.posting = false;
        if (!(err instanceof HttpError)) {
          fail({ kind: "request", err });
          return;
        }
        const refused: HcProblem = { kind: "serve", error: err.message, hint: err.hint };
        if (err.status !== 409) {
          fail(refused);
          return;
        }
        // 409 有两种：已经有任务在跑（另一个窗口、双击）就接着显示那一个；不能由 crew 装就说 serve 给的原因。
        getHc().then(
          (view) => {
            if (view.job?.phase === "running") this.apply(view, false);
            else fail(refused);
          },
          () => fail(refused),
        );
      },
    );
  };

  dismiss = (): void => {
    const dialog = this.snap.dialog;
    if (dialog === null || dialog.step === "installing") return;
    if (dialog.step === "missing") this.later = true;
    this.following = false;
    this.set({ dialog: null });
  };

  check = (): void => {
    const installed = this.snap.installed;
    if (installed === null || !installed.installable || this.snap.dialog !== null) return;
    if (this.snap.check?.kind === "checking") return;
    const target = currentTarget();
    if (installed.state !== "ok" || installed.version === null) {
      // 找到了却跑不起来（`broken`）：对话框说「不能用，重装吗」，不说「没找到」（评审 P2-2）。
      const dialog: HcInstallState = installed.state === "broken" ? { step: "missing", target, reinstall: true } : { step: "missing", target };
      this.set({ dialog, check: null });
      return;
    }
    const current = installed.version;
    this.set({ check: { kind: "checking" } });
    getHcLatest().then(
      (latest) => {
        const outcome = checkOutcome(latest, current, target);
        // 查的这十几秒里对话框可能已经开了（安装任务）：不盖掉它。
        this.set(this.snap.dialog === null ? outcome : { check: outcome.check });
      },
      (err: unknown) => {
        const check: HcCheck = { kind: "error", problem: { kind: "request", err } };
        this.set({ check });
      },
    );
  };
}

/** 新建一个安装器（`hcInstaller.test.ts` 每个用例一个，配假的外壳）；页面用 `hcInstaller()` 的那一份。 */
export function createHcInstaller(): HcInstaller {
  return new LiveInstaller();
}

let live: HcInstaller | null = null;

export function hcInstaller(): HcInstaller | null {
  if (!inShell()) return null;
  live ??= createHcInstaller();
  return live;
}

const NONE = (): null => null;
const NO_SUBSCRIBE = () => () => {};

/** 安装器的当前快照；没有安装器时为 `null`。 */
export function useHcSnapshot(installer: HcInstaller | null): HcSnapshot | null {
  return useSyncExternalStore(
    installer === null ? NO_SUBSCRIBE : installer.subscribe,
    installer === null ? NONE : installer.snapshot,
  );
}
