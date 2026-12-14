import type { UpdateJob, UpdateView } from "../api/update.ts";

export interface ApiMismatch { appApi: number; serveApi: number; serveVersion: string | null }
export type UpdateStep = "serve" | "app" | "stop";

export function updateAllowed(location: "native" | "wsl", appUpdatable: boolean, serveUpdatable: boolean): boolean {
  return appUpdatable && (location === "native" || serveUpdatable);
}

export function nextUpdateStep(location: "native" | "wsl", phase: "start" | "running" | "done" | "failed"): UpdateStep {
  if (phase === "failed" || phase === "running") return "stop";
  if (location === "native" || phase === "done") return "app";
  return "serve";
}

export function mismatchAction(mismatch: ApiMismatch | undefined, appUpdatable: boolean): "app" | "serve" | null {
  if (mismatch === undefined) return null;
  if (mismatch.appApi < mismatch.serveApi && appUpdatable && mismatch.serveVersion !== null && /^\d+\.\d+\.\d+$/u.test(mismatch.serveVersion)) return "app";
  if (mismatch.appApi > mismatch.serveApi) return "serve";
  return null;
}

export function updateErrorText(error: unknown): string {
  if (typeof error !== "object" || error === null || !("message" in error)) return String(error);
  const problem = error as { message: unknown; hint?: unknown; stderr?: unknown };
  return [String(problem.message), typeof problem.hint === "string" ? problem.hint : "", ...(Array.isArray(problem.stderr) ? problem.stderr.map(String) : [])].filter(Boolean).join("\n");
}

/** 界面显示的失败：`unknown`、`no-version` 的文案由界面用 `t()` 给。 */
export type UpdateError = { kind: "text"; text: string } | { kind: "unknown" } | { kind: "no-version" };

export type FollowOutcome = { kind: "wait" } | { kind: "app" } | { kind: "failed"; error: UpdateError };

/**
 * WSL 模式 POST 之后跟踪 serve 的任务：任务只存在 serve 内存里，serve 重启后 `job` 回到 `null`、结果不可知，
 * 不能一直等下去（`restarted`：跟踪期间收到了 `backend-restarted`）。
 */
export function followOutcome(job: UpdateJob | null, restarted: boolean): FollowOutcome {
  if (restarted || job === null) return { kind: "failed", error: { kind: "unknown" } };
  if (job.phase === "running") return { kind: "wait" };
  if (nextUpdateStep("wsl", job.phase) === "app") return { kind: "app" };
  const text = job.problem !== null ? [job.problem.error, job.problem.hint].filter(Boolean).join("\n") : job.log.join("\n");
  return { kind: "failed", error: { kind: "text", text } };
}

/** 不能更新时该写哪一侧的原因：外壳先看，WSL 模式再看 serve（`text` 为 `null` 时用通用文案）；能更新返回 `null`。 */
export type BlockedReason = { side: "app" } | { side: "serve"; text: string | null };

export function blockedReason(location: "native" | "wsl", appUpdatable: boolean, view: UpdateView): BlockedReason | null {
  if (updateAllowed(location, appUpdatable, view.updatable)) return null;
  if (!appUpdatable) return { side: "app" };
  return { side: "serve", text: view.problem?.error ?? null };
}

/** 只认最后一次发出的请求；`invalidate` 让在途的作废（开始跟踪任务前，旧的 `/api/update` 回复不能当作任务状态）。 */
export function latestOnly() {
  let last = 0;
  return {
    next: () => ++last,
    invalidate: () => {
      last++;
    },
    isCurrent: (id: number) => id === last,
  };
}
