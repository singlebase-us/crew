// 员工页：整页内容（不分屏）。Ctrl/⌘+S 经 `save` 命令过来，交给档案编辑器（`widgets/docSave`）；
// 「当前是不是档案标签」由 `App` 判断（标签状态在它那里）。

import { StaffPage } from "../pages/StaffPage";
import { saveDoc } from "../widgets/docSave";
import { contentKey } from "../workspace/model/sheets";
import type { PaneKind } from "../workspace/registry";
import { usePaneDeps } from "./deps";

function StaffContent() {
  const { staff } = usePaneDeps();
  return <StaffPage {...staff} />;
}

export const staffPane: PaneKind<"staff"> = {
  kind: "staff",
  placement: "sheet",
  key: contentKey,
  render: () => <StaffContent />,
  command: (command) => command.kind === "save" && saveDoc("profile"),
};
