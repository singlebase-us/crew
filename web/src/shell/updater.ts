import { useSyncExternalStore } from "react";
import { desktop, getBackend, onBackendRestarted, onBackendState, onServeEvent } from "../api/desktop.ts";
import { inShell, invoke } from "../api/ipc.ts";
import { getUpdate, getUpdateLatest, startUpdate, type UpdateLatest, type UpdateView } from "../api/update.ts";
import { followOutcome, latestOnly, nextUpdateStep, updateAllowed, updateErrorText, type UpdateError } from "./update.ts";

type Dialog = "confirm" | "running" | "failed" | null;
interface Snapshot {
  view: UpdateView | null;
  check: UpdateLatest | null;
  checking: boolean;
  /** 只有手动检查失败才有；自动检查失败什么都不显示（ADR 0012 §5）。 */
  checkError: string | null;
  dialog: Dialog;
  error: UpdateError | null;
  loadError: string | null;
}

const DAY_MS = 24 * 60 * 60 * 1000;
const text = (error: unknown): UpdateError => ({ kind: "text", text: updateErrorText(error) });

/** 状态与副作用；判断都在 `update.ts`、`api/update.ts` 的纯函数里。 */
class Updater {
  private state: Snapshot = { view: null, check: null, checking: false, checkError: null, dialog: null, error: null, loadError: null };
  private listeners = new Set<() => void>();
  private wired = false;
  private ready = false;
  private following = false;
  private refreshes = latestOnly();
  private checkRequest = 0;
  private timer: ReturnType<typeof setInterval> | null = null;

  snapshot = () => this.state;
  subscribe = (fn: () => void) => {
    this.listeners.add(fn);
    this.wire();
    return () => {
      this.listeners.delete(fn);
    };
  };
  private set(patch: Partial<Snapshot>) {
    this.state = { ...this.state, ...patch };
    for (const fn of this.listeners) fn();
  }

  /** serve 连上（`backend-state` 变 ready）才查；`backend-restarted` 前总有一次 ready，所以只在这里查。 */
  private connected = () => {
    this.refresh();
    this.check(false);
    if (this.timer !== null) clearInterval(this.timer);
    this.timer = setInterval(() => {
      if (this.ready) this.check(false);
    }, DAY_MS);
  };
  private wire() {
    if (this.wired) return;
    this.wired = true;
    const ask = () => {
      void getBackend().then((state) => {
        const wasReady = this.ready;
        this.ready = state.phase === "ready";
        if (this.ready && !wasReady) this.connected();
      });
    };
    onBackendState(ask);
    onBackendRestarted(() => {
      if (this.following) this.finish(followOutcome(null, true));
      else this.refresh();
    });
    onServeEvent(
      (event) => {
        if (event.topic === "update") this.refresh();
      },
      () => {
        if (this.ready) this.refresh();
      },
    );
    ask();
  }

  private finish(outcome: ReturnType<typeof followOutcome>) {
    if (outcome.kind === "wait") return;
    this.following = false;
    if (outcome.kind === "app") this.runApp();
    else this.set({ dialog: "failed", error: outcome.error });
  }

  refresh = () => {
    const id = this.refreshes.next();
    getUpdate().then(
      (view) => {
        if (!this.refreshes.isCurrent(id)) return;
        this.set({ view, loadError: null });
        if (this.following) this.finish(followOutcome(view.job, false));
      },
      (error: unknown) => {
        if (!this.refreshes.isCurrent(id)) return;
        const failure = updateErrorText(error);
        if (this.following) {
          this.following = false;
          this.set({ dialog: "failed", error: text(error), loadError: failure });
        } else this.set({ loadError: failure });
      },
    );
  };

  /** `manual`：用户点了按钮，失败要就地显示；自动检查（连上、每 24 小时）失败不提示。 */
  check = (manual: boolean) => {
    if (this.state.checking && !manual) return;
    const id = ++this.checkRequest;
    this.set({ checking: true, checkError: null });
    getUpdateLatest().then(
      (check) => {
        if (id === this.checkRequest) this.set({ check, checking: false });
      },
      (error: unknown) => {
        if (id === this.checkRequest) this.set({ checking: false, checkError: manual ? updateErrorText(error) : null });
      },
    );
  };

  allowed = () => {
    const info = desktop();
    const view = this.state.view;
    return info !== null && view !== null && updateAllowed(info.location.kind, info.appUpdatable === true, view.updatable);
  };
  open = () => {
    if (this.allowed() && this.state.check?.newer) this.set({ dialog: "confirm", error: null });
  };
  close = () => {
    if (this.state.dialog !== "running") this.set({ dialog: null });
  };
  start = () => {
    if (this.state.dialog !== "confirm" || !this.allowed()) return;
    this.set({ dialog: "running", error: null });
    const location = desktop()?.location.kind ?? "native";
    if (nextUpdateStep(location, "start") === "app") {
      this.runApp();
      return;
    }
    this.refreshes.invalidate();
    this.following = true;
    startUpdate().then(
      (view) => {
        this.set({ view });
        this.refresh();
      },
      (error: unknown) => {
        this.following = false;
        this.set({ dialog: "failed", error: text(error) });
      },
    );
  };
  private runApp() {
    const version = this.state.check?.latest;
    if (version === undefined) {
      this.set({ dialog: "failed", error: { kind: "no-version" } });
      return;
    }
    invoke("update_app", { version }).catch((error: unknown) => this.set({ dialog: "failed", error: text(error) }));
  }
}

const updater = new Updater();
const noSubscribe = () => () => {};
const noSnapshot = () => null;

export function useUpdater() {
  const active = inShell();
  const snapshot = useSyncExternalStore(active ? updater.subscribe : noSubscribe, active ? updater.snapshot : noSnapshot);
  return { updater, snapshot };
}
