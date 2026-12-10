// 设置：整页内容（不分屏）。

import { SettingsPage } from "../pages/SettingsPage";
import { contentKey } from "../workspace/model/sheets";
import type { PaneKind } from "../workspace/registry";
import { usePaneDeps } from "./deps";

function SettingsContent({ section }: { section: "terminal" | "keys" | null }) {
  const { settings } = usePaneDeps();
  return <SettingsPage {...settings} section={section} />;
}

export const settingsPane: PaneKind<"settings"> = {
  kind: "settings",
  placement: "sheet",
  key: contentKey,
  render: (content) => <SettingsContent section={content.section} />,
};
