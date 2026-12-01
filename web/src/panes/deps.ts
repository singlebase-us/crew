// 面板内容要用的应用数据（PLAN §4.26）：员工详情、在岗名字、界面明暗等都在 `App` 里，经这个 context
// 交给 `panes/` 注册的内容。工作区（`workspace/`）只传 `PaneEnv`，不认识这些。

import { createContext, useContext } from "react";
import type { Deferred } from "../api/client";
import type { StaffDetail } from "../api/types";
import type { FlowPageProps } from "../pages/FlowPage";
import type { SettingsPageProps } from "../pages/SettingsPage";
import type { StaffPageProps } from "../pages/StaffPage";
import type { Theme } from "../shell/theme";
import type { PaneTitle } from "../workspace/registry";

export interface PaneDeps {
  /**
   * 员工页要的东西。是哪个员工由内容 `{kind: "staff", name}` 决定（架构评审 W3），这里只给「按名字取」的
   * 能力，不给按路由算好的一整份 props：员工页在后台常驻时，地址栏换了也不会把它的数据换掉。
   */
  staff: Omit<StaffPageProps, "detail" | "error" | "loading" | "onDelete"> & {
    detailOf(name: string): { detail: StaffDetail | null; error: Deferred | null; loading: boolean };
    /** 「删除…」：打开这个员工的删除确认弹层。 */
    onDelete(name: string): void;
  };
  flow: FlowPageProps;
  term: {
    /** 地址 → 给人看的名字（DESIGN 第 24 条）；认不出时为 `null`。 */
    label(address: string): string | null;
    uiTheme: Theme;
    /** 标题栏：名字、地址提示、cwd、状态图标（同左栏）。 */
    titleOf(address: string): PaneTitle;
    /**
     * 能不能连：为假 = 恢复布局后在岗列表还没回来，先不握手。按名也接不回的地址由 `App` 直接去掉那一格
     * （§4.26 交互模型 v2 X3），不会走到这里。
     */
    ready: boolean;
    /** 右键「退出」：结束这个终端（不确认，和左栏同一个动作）。 */
    end(address: string): void;
    /** 终端自己结束了（X1）：移除它的格子；`exitCode` 非零时弹提示。要是稳定的引用（面板按它订阅）。 */
    ended(address: string, exitCode: number | null): void;
  };
  settings: Omit<SettingsPageProps, "section">;
}

export const PaneDepsContext = createContext<PaneDeps | null>(null);

export function usePaneDeps(): PaneDeps {
  const deps = useContext(PaneDepsContext);
  if (deps === null) throw new Error("pane content rendered outside PaneDepsContext");
  return deps;
}
