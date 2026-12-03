// 主窗口在 serve 连上之前、连不上、重启时画什么（PLAN §4.12「启动」）：问外壳 `get_backend`，
// 外壳每次状态可能变了就发 `backend-state`，这里再问一次（事件不带内容，晚到的事件带不来旧状态）。
// 判断在 `boot.ts`；真界面作为 children 传进来（`main.tsx`），这里不引 `App`。

import { type ReactNode, useEffect, useRef, useState } from "react";
import { type BackendState, getBackend, loadDesktop, onBackendState } from "../api/desktop";
import { useT } from "../i18n/I18nProvider";
import { type Boot as BootState, bootView, nextBoot, reconnecting } from "./boot";
import { Skeleton } from "./Skeleton";

export interface BootProps {
  initial: BackendState;
  /** 失败之后又连上了：终端流在失败时都以 1012 结束了，由 `main.tsx` 让会话服务现在就重连。 */
  onRecovered: () => void;
  children: ReactNode;
}

export function Boot({ initial, onRecovered, children }: BootProps) {
  const t = useT();
  const [boot, setBoot] = useState<BootState>(() => nextBoot({ state: initial, appShown: false }, initial));
  const failedBefore = useRef(false);
  const phase = boot.state.phase;
  useEffect(() => {
    if (phase === "failed") failedBefore.current = true;
    if (phase === "ready" && failedBefore.current) {
      failedBefore.current = false;
      onRecovered();
    }
  }, [phase, onRecovered]);
  useEffect(() => {
    let live = true;
    // 连着几个事件时请求可能乱序回来，只认最后发出的那一个。
    let latest = 0;
    const ask = () => {
      const mine = ++latest;
      void getBackend().then(async (state) => {
        // 连上了：`api` / `build` 这时才有，先读好再挂真界面。
        if (state.phase === "ready") await loadDesktop();
        if (live && mine === latest) setBoot((prev) => nextBoot(prev, state));
      });
    };
    const off = onBackendState(ask);
    // 首帧之前读到的状态可能已经过时（订阅之前的事件收不到）。
    ask();
    return () => {
      live = false;
      off();
    };
  }, []);
  const view = bootView(boot);
  if (view !== "app") return <Skeleton state={boot.state} />;
  return (
    <>
      {reconnecting(boot) ? (
        <div id="boot-reconnecting" className="banner boot-banner" role="status">
          {t("crew serve stopped; reconnecting…")}
        </div>
      ) : null}
      {children}
    </>
  );
}
