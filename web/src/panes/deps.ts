// 面板内容要用的应用数据（PLAN §4.26）：员工详情、在岗名字、界面明暗等都在 `App` 里，经这个 context
// 交给 `panes/` 注册的内容。工作区（`workspace/`）只传 `PaneEnv`，不认识这些。

import { createContext, useContext } from "react";
import type { FlowPageProps } from "../pages/FlowPage";
import type { SettingsPageProps } from "../pages/SettingsPage";
import type { StaffPageProps } from "../pages/StaffPage";
import type { Theme } from "../shell/theme";
import type { PaneTitle } from "../workspace/registry";

export interface PaneDeps {
  /**
   * 员工页要的东西。是哪个员工由内容 `{kind: "staff", name}` 决定（架构评审 W3）；详情和小标签每一页自己持有
   * （交互模型 v2 O2），这里只给各页共用的数据与动作。
   */
  staff: Omit<StaffPageProps, "name" | "visible" | "onDelete" | "onRename"> & {
    /** 「删除…」：打开这个员工的删除确认弹层。 */
    onDelete(name: string): void;
    /** 「重命名…」：打开这个员工的改名弹层。 */
    onRename(name: string): void;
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
    /**
     * 终端自己报了目录（OSC 633 / OSC 7，V3）：标题栏当场换，不用等 `/cwd`。要是稳定的引用（面板按它订阅）。
     */
    cwdReported(address: string, cwd: string): void;
    /** 用户在这个终端里提交了一行（回车，V3）：去抖之后读一次 `/cwd`。要是稳定的引用。 */
    lineSubmitted(address: string): void;
    /** 接上了（含重连，V3）：attach 的重绘不重放 OSC，焦点那一格要重读一次 `/cwd`。要是稳定的引用。 */
    reattached(address: string): void;
  };
  settings: Omit<SettingsPageProps, "section">;
  /** 整页改动页（crew-rs#327）。 */
  changes: {
    /** 地址 → 给人看的名字（同终端标签）；认不出时为 `null`。 */
    label(address: string): string | null;
  };
}

export const PaneDepsContext = createContext<PaneDeps | null>(null);

export function usePaneDeps(): PaneDeps {
  const deps = useContext(PaneDepsContext);
  if (deps === null) throw new Error("pane content rendered outside PaneDepsContext");
  return deps;
}
