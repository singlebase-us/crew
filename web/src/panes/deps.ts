// 面板内容要用的应用数据（PLAN §4.26）：员工详情、在岗名字、界面明暗等都在 `App` 里，经这个 context
// 交给 `panes/` 注册的内容。工作区（`workspace/`）只传 `PaneEnv`，不认识这些。

import { createContext, useContext } from "react";
import type { FlowPageProps } from "../pages/FlowPage";
import type { SettingsPageProps } from "../pages/SettingsPage";
import type { StaffPageProps } from "../pages/StaffPage";
import type { Theme } from "../shell/theme";

export interface PaneDeps {
  /** 员工页的全部 props（详情按 hash 里的名字在 `App` 里取）。 */
  staff: StaffPageProps;
  flow: FlowPageProps;
  term: {
    /** 地址 → 给人看的名字（DESIGN 第 24 条）；认不出时为 `null`。 */
    label(address: string): string | null;
    uiTheme: Theme;
  };
  settings: Omit<SettingsPageProps, "section">;
}

export const PaneDepsContext = createContext<PaneDeps | null>(null);

export function usePaneDeps(): PaneDeps {
  const deps = useContext(PaneDepsContext);
  if (deps === null) throw new Error("pane content rendered outside PaneDepsContext");
  return deps;
}
