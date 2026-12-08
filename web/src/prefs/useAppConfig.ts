// React 口：读 app.toml 的当前视图（`prefs/store` 的那一份）。单独一个文件，让 `store.ts` 与
// `appToml.ts` 保持能直接 `node --test`（`prefs/` 也不许 import `term/`、`shell/`、`widgets/`）。

import { useSyncExternalStore } from "react";
import { appConfigStore, type ConfigState } from "./store.ts";

export function useAppConfigState(): ConfigState {
  const store = appConfigStore();
  return useSyncExternalStore(store.subscribe, store.state);
}
