// 启动与重连时主窗口画什么（PLAN §4.12「启动」，用户 2026-12-03：连 WSL 时直接进主界面的骨架屏，
// 不再有单独的「正在启动 crew serve…」页）。外壳的 `get_backend` 说连接到了哪一步，这里决定画骨架、
// 画真界面，还是画失败；纯函数，`boot.test.ts` 测。

import type { BackendState } from "../api/desktop";

/** `skeleton`：骨架 + 「正在连接」；`app`：真界面；`failed`：骨架 + 失败原因与操作。 */
export type BootView = "skeleton" | "app" | "failed";

export interface Boot {
  state: BackendState;
  /** 真界面已经挂上、数据还在：serve 中途重启（W5）时留着它，只加一条「正在重新连接」。 */
  appShown: boolean;
}

export const BOOT_START: Boot = { state: { phase: "connecting", location: null, restart: false }, appShown: false };

/** 收到外壳的新状态。失败之后真界面卸掉：重试连上的可能是换过的 serve，从头拉数据。 */
export function nextBoot(prev: Boot, state: BackendState): Boot {
  switch (state.phase) {
    case "ready":
      return { state, appShown: true };
    case "failed":
      return { state, appShown: false };
    case "connecting":
      return { state, appShown: prev.appShown && state.restart };
  }
}

export function bootView(boot: Boot): BootView {
  if (boot.state.phase === "failed") return "failed";
  return boot.appShown ? "app" : "skeleton";
}

/** 真界面上要不要挂「正在重新连接」的横条。 */
export function reconnecting(boot: Boot): boolean {
  return boot.appShown && boot.state.phase === "connecting";
}
