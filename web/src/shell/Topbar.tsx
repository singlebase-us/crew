// 主区顶栏（PLAN §4.26）：一行 = 左端（只在左栏收起时出现的展开按钮）、标签栏、`+` 新建、右端（只在右侧侧栏
// 收起时出现的展开按钮）。搜索框与设置 / 协作图 / lint / 帮助都在左栏底部（`AsideFoot`）——用户 2026-12-01 定的：
// 左栏收起时图标行跟着收起（用户 2026-12-01 17:0x：收起后连 crew 名字也不要了，标识只留在左栏顶部）。
// 「招聘」不在顶栏了：用户 2026-12-09 要求收进左栏，放在「员工档案」一节的标题行右端（`StaffList`）。
//
// 标签栏由 `App` 组装好传进来（`workspace/view/SheetBar`），顶栏只管排位置。
//
// 桌面 app 里这一行同时是窗口标题栏（PLAN §4.12「窗口控制」，2026-12-02 用户拍板）：
// `data-tauri-drag-region` 取 `deep` 让整行（含标签之间的空隙）可拖动、双击最大化，右端多三个
// 窗口按钮。浏览器里没有外壳数据，`windowButtons()` 返回 null，拖动属性与按钮都不出现。

import { useEffect, useMemo, useState, type ReactNode } from "react";
import { GitBranch, PanelLeftOpen, PanelRightOpen } from "lucide-react";
import { desktop } from "../api/desktop";
import { tauriWindowGlobal } from "../api/ipc";
import { useT } from "../i18n/I18nProvider";
import { useKeyLabel } from "../keymap/KeymapProvider.tsx";
import { Hint } from "../widgets/Tooltip.tsx";
import {
  buttonLabels,
  dragRegion,
  press,
  readMaximized,
  windowButtons,
  type WindowApi,
} from "./windowButtons";

export interface TopbarProps {
  asideOpen: boolean;
  onShowAside: () => void;
  /** 标签栏（`workspace/view/SheetBar`），由 `App` 组装好传进来。 */
  tabs: ReactNode;
  /** 右侧侧栏（改动，crew-rs#327）开着没有；按钮常驻，收起后也在这里开。 */
  railOpen: boolean;
  onToggleRail: () => void;
  /**
   * 右栏正跟着的那个 agent（`shell/rail.ts::railSubject`）：名字与它 worktree 的分支。分支按钮上显示分支名；还没选中
   * agent 时为 `null`，按钮只有图标。
   */
  railBranch: { name: string; branch: string | null } | null;
}

/**
 * 窗口现在是不是最大化。最大化 / 还原无论从哪来（按钮、双击拖动区、Win+↑、贴靠）都会改视口大小，
 * 所以每次 `resize` 问一次外壳；拖着改大小时一连串请求可能乱序回来，只认最后发出的那一个。
 */
function useMaximized(win: WindowApi | null): boolean {
  const [maximized, setMaximized] = useState(false);
  useEffect(() => {
    if (win === null) return;
    let latest = 0;
    let live = true;
    const sync = () => {
      const ask = ++latest;
      void readMaximized(win).then((value) => {
        if (live && ask === latest && value !== null) setMaximized(value);
      });
    };
    sync();
    window.addEventListener("resize", sync);
    return () => {
      live = false;
      window.removeEventListener("resize", sync);
    };
  }, [win]);
  return maximized;
}

/** 10px 线框图标，颜色跟 `currentColor`（主题变量），不依赖字体里有没有「还原」那个字形。 */
function WinIcon({ shape }: { shape: "minimize" | "maximize" | "restore" | "close" }) {
  return (
    <svg width="10" height="10" viewBox="0 0 10 10" aria-hidden="true" focusable="false">
      {shape === "minimize" ? <path d="M0 5.5h10" /> : null}
      {shape === "maximize" ? <rect x="0.5" y="0.5" width="9" height="9" /> : null}
      {shape === "restore" ? (
        <>
          <rect x="0.5" y="2.5" width="7" height="7" />
          <path d="M2.5 2.5v-2h7v7h-2" />
        </>
      ) : null}
      {shape === "close" ? <path d="M0.5 0.5l9 9M9.5 0.5l-9 9" /> : null}
    </svg>
  );
}

export function Topbar(props: TopbarProps) {
  const t = useT();
  const sidebarKey = useKeyLabel("toggle_sidebar");
  const railKey = useKeyLabel("toggle_rail");
  const shell = desktop();
  const tauri = tauriWindowGlobal();
  const win = useMemo(() => windowButtons(shell, tauri), [shell, tauri]);
  return (
    <header className={win === null || props.railOpen ? undefined : "custom-frame"} data-tauri-drag-region={dragRegion(shell, tauri)}>
      {props.asideOpen ? null : (
        <div className="tb-left">
          <Hint label={t("Show the sidebar")} keys={sidebarKey.keys}>
            <button
              id="aside-toggle"
              className="icon-btn"
              type="button"
              aria-label={t("Show the sidebar")}
              aria-keyshortcuts={sidebarKey.aria}
              aria-expanded={false}
              aria-controls="aside"
              onClick={props.onShowAside}
            >
              <PanelLeftOpen size={14} aria-hidden="true" />
            </button>
          </Hint>
        </div>
      )}
      {props.tabs}
      {/* 右侧侧栏开着时它占着窗口右上角（从顶到底，用户 2026-12-09）：展开按钮与窗口按钮都在侧栏顶部，这里不画。 */}
      <div className="tb-right">
        <BranchButton subject={props.railBranch} open={props.railOpen} onToggle={props.onToggleRail} />
        {props.railOpen ? null : (
          <Hint label={t("Show the changes panel")} keys={railKey.keys}>
            <button
              id="rail-toggle"
              className="icon-btn"
              type="button"
              aria-label={t("Show the changes panel")}
              aria-expanded={false}
              aria-controls="rail"
              aria-keyshortcuts={railKey.aria}
              onClick={props.onToggleRail}
            >
              <PanelRightOpen size={14} aria-hidden="true" />
            </button>
          </Hint>
        )}
      </div>
      {props.railOpen ? null : <WindowButtons />}
    </header>
  );
}

/**
 * 分支按钮（用户 2026-12-09）：在右栏开关旁边，显示右栏正跟着的 agent 的分支名（还没有就只有图标），点它开关右栏——
 * 和开关按钮同一个动作、同一个 `aria-expanded`，分支名让人不打开右栏也知道它跟着谁。名字与动作都在统一的提示
 * （Radix Tooltip，`Hint`）和 `aria-label` 里。
 */
function BranchButton({ subject, open, onToggle }: { subject: TopbarProps["railBranch"]; open: boolean; onToggle: () => void }) {
  const t = useT();
  const keys = useKeyLabel("toggle_rail");
  const label =
    subject === null
      ? open
        ? t("Hide the changes panel")
        : t("Show the changes panel")
      : open
        ? t("Hide the changes of {name} (branch {branch})", { name: subject.name, branch: subject.branch ?? t("(detached HEAD)") })
        : t("Show the changes of {name} (branch {branch})", { name: subject.name, branch: subject.branch ?? t("(detached HEAD)") });
  return (
    <Hint label={label} keys={keys.keys}>
      <button
        id="rail-branch"
        type="button"
        className={open ? "icon-btn tb-branch on" : "icon-btn tb-branch"}
        aria-label={label}
        aria-expanded={open}
        aria-controls="rail"
        aria-keyshortcuts={keys.aria}
        onClick={onToggle}
      >
        <GitBranch size={14} aria-hidden="true" />
        {subject?.branch ? <span className="tb-branch-name mono">{subject.branch}</span> : null}
      </button>
    </Hint>
  );
}

/** 右端的三个窗口按钮；不在桌面 app 里时什么都不画。骨架屏同用：连 serve 的时候窗口也要能关、能拖。 */
export function WindowButtons() {
  const t = useT();
  const shell = desktop();
  const tauri = tauriWindowGlobal();
  // 两个全局在页面生命周期内不变；记住同一个窗口对象，`useMaximized` 的监听才不会每次渲染重挂。
  const win = useMemo(() => windowButtons(shell, tauri), [shell, tauri]);
  const maximized = useMaximized(win);
  const labels = buttonLabels(t, maximized);
  if (win === null) return null;
  return (
    <div className="win-buttons" role="group" aria-label={t("Window controls")}>
      <Hint label={labels.minimize}>
        <button
          className="win-button"
          type="button"
          data-command="minimize"
          aria-label={labels.minimize}
          onClick={() => void press(() => win.minimize())}
        >
          <WinIcon shape="minimize" />
        </button>
      </Hint>
      <Hint label={labels.maximize}>
        <button
          className="win-button"
          type="button"
          data-command="maximize"
          aria-label={labels.maximize}
          onClick={() => void press(() => win.toggleMaximize())}
        >
          <WinIcon shape={maximized ? "restore" : "maximize"} />
        </button>
      </Hint>
      <Hint label={labels.close}>
        <button
          className="win-button"
          type="button"
          data-command="close"
          aria-label={labels.close}
          onClick={() => void press(() => win.close())}
        >
          <WinIcon shape="close" />
        </button>
      </Hint>
    </div>
  );
}
