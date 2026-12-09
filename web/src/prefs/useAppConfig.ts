// React 口：读 app.toml 的当前视图（`prefs/store` 的那一份）。单独一个文件，让 `store.ts` 与
// `appToml.ts` 保持能直接 `node --test`（`prefs/` 也不许 import `term/`、`shell/`、`widgets/`）。

import { useSyncExternalStore } from "react";
import { appConfigStore, type ConfigState } from "./store.ts";

export function useAppConfigState(): ConfigState {
  const store = appConfigStore();
  return useSyncExternalStore(store.subscribe, store.state);
}

/** `[keys]` 的原始值（`store.keys()`）：只在它的引用变了时重渲染（改别的设置不重算键表）。 */
export function useAppKeys(): unknown {
  const store = appConfigStore();
  return useSyncExternalStore(store.subscribe, store.keys);
}
