// 把具体页面注册成工作区的内容（PLAN §4.26）。`panes/` 是唯一同时 import `workspace/registry.ts`
// 与具体页面的地方；`App` 启动时调一次 `registerPanes`。

import { registerPane } from "../workspace/registry";
import { changesPane } from "./changes";
import { flowPane } from "./flow";
import { settingsPane } from "./settings";
import { staffPane } from "./staff";
import { termPane } from "./term";

export { type PaneDeps, PaneDepsContext } from "./deps";

export function registerPanes(): void {
  registerPane(termPane);
  registerPane(flowPane);
  registerPane(staffPane);
  registerPane(settingsPane);
  registerPane(changesPane);
}
