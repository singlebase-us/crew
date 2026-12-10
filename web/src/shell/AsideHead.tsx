// 左栏顶部：收起按钮 + 应用名（用户 2026-11-30：左栏占满左侧整个高度，像 herdr app 那样；
// 顶栏只盖主区）。高度和顶栏一样，两条下边线连成一条。
//
// 收起按钮和顶栏的展开按钮用同一个 id `#aside-toggle`（verify-crew 的稳定句柄）：左栏展开时只
// 渲染这里的，收起时只渲染顶栏的，页面上始终只有一个。顶栏不引这个文件，反过来也一样。

import { PanelLeftClose } from "lucide-react";
import { desktop } from "../api/desktop";
import { tauriWindowGlobal } from "../api/ipc";
import { useT } from "../i18n/I18nProvider";
import { useKeyLabel } from "../keymap/KeymapProvider.tsx";
import { dragRegion } from "./windowButtons";
import { Hint } from "../widgets/Tooltip.tsx";
import { CrewLogo } from "../widgets/CrewLogo.tsx";

export interface AsideHeadProps {
  onCollapse: () => void;
}

export function AsideHead({ onCollapse }: AsideHeadProps) {
  const t = useT();
  const sidebarKey = useKeyLabel("toggle_sidebar");
  // 桌面 app：左栏顶部与顶栏同高，也是窗口拖动区（PLAN §4.12「窗口控制」，
  // 2026-12-02 用户拍板保留），双击最大化；收起按钮是可点元素，drag.js 会跳过它。
  const shell = desktop();
  const tauri = tauriWindowGlobal();
  return (
    <div className="aside-head" data-tauri-drag-region={dragRegion(shell, tauri)}>
      <Hint label={t("Hide the sidebar")} keys={sidebarKey.keys}>
        <button
          id="aside-toggle"
          className="icon-btn"
          type="button"
          aria-label={t("Hide the sidebar")}
          aria-keyshortcuts={sidebarKey.aria}
          aria-expanded={true}
          aria-controls="aside"
          onClick={onCollapse}
        >
          <PanelLeftClose size={14} aria-hidden="true" />
        </button>
      </Hint>
      <b className="brand">
        <CrewLogo />
        crew
      </b>
    </div>
  );
}
