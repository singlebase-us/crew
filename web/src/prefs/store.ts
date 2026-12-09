// app.toml 的当前视图、订阅与写入队列（PLAN §4.36.4、§4.36.6）：页面里唯一的这一份状态，
// 主题 / 语言 / 界面字体 / 终端设置都从这里读，改的时候先在本机生效再排队写。
//
// 顺序的三条规则（§4.36.6）：
// 1. 改动先在界面上生效（`change` 直接改 `values`），再进队列；
// 2. 同一时刻最多一个 `set_app_config` 在途，在途期间的改动按键合并成下一批（`pending` 按路径去重）；
// 3. 队列空了才用外壳返回的视图覆盖界面值（否则连按缩放会被较早的回复拉回去）；写失败就重新读一次，
//    界面回到文件里的值。
//
// 文件读不出（语法错等）时运行中保留上一份好的值，启动时用默认值（§4.36.8）；坏了只按 revision 提示一次。

import type { AppConfigError, AppConfigView, Op } from "../api/appConfig.ts";
import { applyOps, opsFor, resolveAppConfig, type ConfigValues, type Problem, type SettingsValues, type Validators } from "./appToml.ts";

/** 外壳那边的三件事；单测用假的。 */
export interface AppConfigIo {
  get(): Promise<AppConfigView>;
  set(ops: readonly Op[]): Promise<AppConfigView>;
  onChanged(handler: () => void): () => void;
}

/** 要弹 toast 的两件事：文件坏了（每 revision 一次）、写失败（带外壳的 message + hint）。 */
export type ConfigNotice =
  | { kind: "broken"; revision: number; error: AppConfigError }
  | { kind: "write"; message: string; hint: string };

export interface ConfigState {
  view: AppConfigView;
  /** 界面上正在生效的值（含排队中的改动）。 */
  values: SettingsValues;
  /** 坏值 / 忽略的键（§4.36.8 的横幅内容）；`view.error` 单独取。 */
  problems: Problem[];
  /**
   * `[keys]` 的原始值（PLAN §4.39.6）：最后一份读成功的视图里的 `doc.keys`，再套上排队中的改动；没写是
   * `undefined`。这里不解释它（含义只在 `keymap/`）。文件读不出时不变，内容没变时引用不变。
   */
  keys: unknown;
}

export interface ConfigStore {
  state(): ConfigState;
  subscribe(listener: () => void): () => void;
  /** 启动时读一次（`loadAppConfig`）；同时开始听 `app-config-changed`。 */
  load(): Promise<AppConfigView>;
  /** 改动：先在本机生效，再排队写。 */
  change(changes: Partial<SettingsValues>): void;
  /**
   * 字段表以外的改动（`[keys]` 的 `set` / `remove`）：与 `change` 同一个队列、按路径合并；`keys` 下的改动
   * 先在 `keys()` 上生效。
   */
  edit(ops: readonly Op[]): void;
  /** 同 `state().keys`。 */
  keys(): unknown;
  /** 迁移：直接写一次并等结果，不排队（此时还没有别的写）。 */
  write(ops: readonly Op[]): Promise<AppConfigView>;
  /** toast 的订阅（`shell/ToastProvider` 注册）。 */
  onNotice(listener: (notice: ConfigNotice) => void): () => void;
  /**
   * 这个 revision 的坏文件提示还没发过？是就记下并返回 `true`。启动时那次通知在订阅之前，
   * 界面挂载后用它补弹一条，且与 `adopt` 共用同一个记号（切语言、重挂载都不会再弹）。
   */
  markNoticed(revision: number): boolean;
  /** 退订 `app-config-changed`；测试与卸载用。 */
  stop(): void;
}

export function createConfigStore(io: AppConfigIo, valid: Validators): ConfigStore {
  // 文件读之前的视图：什么都不知道。`path` 空着，设置页据此不显示路径。
  let view: AppConfigView = { path: "", revision: 0, exists: false, doc: {}, error: null };
  let good: ConfigValues | null = null;
  let problems: Problem[] = [];
  let values: SettingsValues = resolveAppConfig(view, null, valid).values;
  /** 最后一份读成功的视图里的 `doc.keys`（与 `good` 同时记下）。 */
  let goodKeys: unknown = undefined;
  let keys: unknown = undefined;
  const pending = new Map<string, Op>();
  const listeners = new Set<() => void>();
  const notices = new Set<(notice: ConfigNotice) => void>();
  let inFlight = false;
  /** 队列没空时收到的视图：等队列空了再用。 */
  let waiting: AppConfigView | null = null;
  let notified = -1;
  let stopWatch: (() => void) | null = null;
  let state: ConfigState = { view, values, problems, keys };

  function publish(): void {
    state = { view, values, problems, keys };
    for (const listener of listeners) listener();
  }

  function notify(notice: ConfigNotice): void {
    for (const listener of notices) listener(notice);
  }

  /** 坏文件提示只按 revision 发一次（§4.36.8）。 */
  function markNoticed(revision: number): boolean {
    if (notified === revision) return false;
    notified = revision;
    return true;
  }

  /** 只接受更大的 revision（§4.35 的顺序规矩、§4.36.6）。 */
  function adopt(next: AppConfigView): void {
    if (next.revision <= view.revision) return;
    view = next;
    recompute();
    if (next.error !== null && notices.size > 0 && markNoticed(next.revision)) {
      notify({ kind: "broken", revision: next.revision, error: next.error });
    }
    publish();
  }

  /** 重算界面上生效的值：文件能解析就用它（读不出时运行中保留上一份好的）。 */
  function recompute(): void {
    const resolved = resolveAppConfig(view, good, valid);
    values = resolved.values;
    problems = resolved.problems;
    if (view.error === null && view.doc !== null) {
      good = resolved;
      goodKeys = view.doc.keys;
    }
    setKeys(goodKeys);
  }

  /** 换上新的 `[keys]`；内容与现在相同就留着原来的引用（`App.tsx` 按引用重算键表）。 */
  function setKeys(next: unknown): void {
    if (JSON.stringify(next) !== JSON.stringify(keys)) keys = next;
  }

  function enqueue(ops: readonly Op[]): void {
    for (const op of ops) pending.set(op.path.join("\u001f"), op);
    pump();
  }

  /** 写失败后回到文件里的值：revision 不变也算换了一次内容，所以这里不要求更大的 revision。 */
  function restore(next: AppConfigView): void {
    if (next.revision < view.revision) return;
    view = next;
    recompute();
    publish();
  }

  /** 队列空了才覆盖界面值；没空先放着，等下一批回来或空了再用。 */
  function settle(next: AppConfigView): void {
    if (pending.size > 0 || inFlight) {
      keepWaiting(next);
      return;
    }
    waiting = null;
    adopt(next);
  }

  /** 队列没空时收到的视图：留 revision 最大的那一份（较旧的回复不能把较新的盖掉）。 */
  function keepWaiting(next: AppConfigView): void {
    if (waiting === null || next.revision > waiting.revision) waiting = next;
  }

  function pump(): void {
    if (inFlight || pending.size === 0) return;
    const batch = [...pending.values()];
    pending.clear();
    inFlight = true;
    io.set(batch).then(
      (next) => {
        inFlight = false;
        if (pending.size === 0) {
          // 队列空了：在途期间收到的较新视图（手改的 `get` 先回来）不能丢。
          const latest = waiting !== null && waiting.revision > next.revision ? waiting : next;
          waiting = null;
          adopt(latest);
          return;
        }
        keepWaiting(next);
        pump();
      },
      (err: unknown) => {
        inFlight = false;
        pending.clear();
        waiting = null;
        const problem = asProblem(err);
        notify(problem === null ? { kind: "write", message: String(err), hint: "" } : { kind: "write", ...problem });
        void reload();
      },
    );
  }

  function refresh(): Promise<AppConfigView> {
    return io.get().then((next) => {
      settle(next);
      return next;
    });
  }

  function reload(): Promise<AppConfigView> {
    return io.get().then(
      (next) => {
        if (pending.size === 0 && !inFlight) restore(next);
        return next;
      },
      (err: unknown) => {
        console.warn("crew: get_app_config failed while recovering", err);
        return view;
      },
    );
  }

  return {
    state: () => state,
    subscribe(listener) {
      listeners.add(listener);
      return () => listeners.delete(listener);
    },
    onNotice(listener) {
      notices.add(listener);
      // 启动时读到的坏文件在界面挂上之前就到了（那时没人收）：这里补给第一个订阅者，
      // 与 `adopt` 共用同一个记号，同一个 revision 只弹一次（切语言、重挂载都不会再弹）。
      if (view.error !== null && markNoticed(view.revision)) {
        const notice: ConfigNotice = { kind: "broken", revision: view.revision, error: view.error };
        queueMicrotask(() => listener(notice));
      }
      return () => {
        notices.delete(listener);
      };
    },
    markNoticed,
    load() {
      if (stopWatch === null) stopWatch = io.onChanged(() => void refresh());
      return refresh();
    },
    change(changes) {
      values = { ...values, ...changes };
      publish();
      enqueue(opsFor(changes));
    },
    edit(ops) {
      const own = ops.filter((op) => op.path[0] === "keys");
      if (own.length > 0) {
        setKeys(applyOps({ keys }, own)?.keys);
        publish();
      }
      enqueue(ops);
    },
    keys: () => keys,
    write(ops) {
      return io.set(ops).then((next) => {
        adopt(next);
        return next;
      });
    },
    stop() {
      stopWatch?.();
      stopWatch = null;
    },
  };
}

/** 外壳拒绝写的 `Problem`（`desktop.ts` 同形）；形状不对返回 `null`。 */
function asProblem(value: unknown): { message: string; hint: string } | null {
  if (typeof value !== "object" || value === null) return null;
  const problem = value as Record<string, unknown>;
  if (typeof problem.message !== "string") return null;
  return { message: problem.message, hint: typeof problem.hint === "string" ? problem.hint : "" };
}

let singleton: ConfigStore | null = null;

/**
 * 页面里那一份 store（`main.tsx` 启动时先建它：外壳的两条命令 + 语言表 / 主题表两个校验）。
 * `prefs/` 不许 import `term/`、`shell/`、`widgets/`，对 `api/` 也只留 `import type`（§4.36.4），
 * 所以校验与 IPC 都从调用方（`main.tsx`）传进来。
 */
export function openAppConfig(valid: Validators, io: AppConfigIo): ConfigStore {
  singleton ??= createConfigStore(io, valid);
  return singleton;
}

export function appConfigStore(): ConfigStore {
  if (singleton === null) throw new Error("crew: openAppConfig must run before anyone reads app.toml");
  return singleton;
}

export type { Problem };
