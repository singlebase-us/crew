// 员工页：整页内容（不分屏）。Ctrl/⌘+S 经 `save` 命令过来，交给档案编辑器（`widgets/docSave`）；
// 「当前是不是档案标签」由 `App` 判断（标签状态在它那里）。

import { StaffPage } from "../pages/StaffPage";
import { confirmDiscard } from "../widgets/dirty";
import { saveDoc } from "../widgets/docSave";
import { contentKey } from "../workspace/model/sheets";
import type { PaneKind } from "../workspace/registry";
import { usePaneDeps } from "./deps";

function StaffContent({ name }: { name: string }) {
  const { staff } = usePaneDeps();
  const { detailOf, onDelete, ...rest } = staff;
  return <StaffPage {...rest} {...detailOf(name)} onDelete={() => onDelete(name)} />;
}

export const staffPane: PaneKind<"staff"> = {
  kind: "staff",
  placement: "sheet",
  key: contentKey,
  // 员工名从内容里取，不从地址栏取（架构评审 W3）。
  render: (content) => <StaffContent name={content.name} />,
  command: (command) => command.kind === "save" && saveDoc("profile"),
  // 关闭员工页前问一句：有未保存的修改时确认放弃（§4.26「关闭」）。
  canClose: () => confirmDiscard(),
};
