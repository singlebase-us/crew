// 页面从哪拿 herdr-core 的安装器（`hcInstall.ts` 的 `HcInstaller`）。
//
// 现在只是界面 demo：只有开发构建（`__CREW_DEV__`，vite dev）里 mock 装的那一份
// （`web/dev/mock/hc.ts` 挂在 `__CREW_MOCK_HC__` 上）；正式构建里恒为 `null`，对话框与设置页那一节都不出现，
// 判断与全局名随 `__CREW_DEV__ = false` 一起被裁掉（`web/bundle.test.ts`）。接真实检测与安装时换掉这里。

import { useSyncExternalStore } from "react";
import type { HcInstaller, HcSnapshot } from "./hcInstall.ts";

export function hcInstaller(): HcInstaller | null {
  if (typeof __CREW_DEV__ === "undefined" || !__CREW_DEV__) return null;
  return (globalThis as { __CREW_MOCK_HC__?: HcInstaller }).__CREW_MOCK_HC__ ?? null;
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
