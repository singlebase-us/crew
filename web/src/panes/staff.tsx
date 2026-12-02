// 员工页：整页内容（不分屏），每个员工一个（交互模型 v2 O2）。详情与小标签由 `StaffPage` 自己持有；Ctrl/⌘+S 经
// `save` 命令过来，交给这个员工的档案编辑器（`widgets/docSave`，只在这一页可见且在档案标签上时登记）。

import { StaffPage } from "../pages/StaffPage";
import { confirmDiscard } from "../widgets/dirty";
import { saveDoc } from "../widgets/docSave";
import { contentKey } from "../workspace/model/sheets";
import type { PaneKind } from "../workspace/registry";
import { usePaneDeps } from "./deps";

function StaffContent({ name, visible }: { name: string; visible: boolean }) {
  const { staff } = usePaneDeps();
  const { onDelete, onRename, ...rest } = staff;
  return (
    <StaffPage
      {...rest}
      name={name}
      visible={visible}
      onDelete={() => onDelete(name)}
      onRename={() => onRename(name)}
    />
  );
}

export const staffPane: PaneKind<"staff"> = {
  kind: "staff",
  placement: "sheet",
  key: contentKey,
  // 员工名从内容里取，不从地址栏取（架构评审 W3）。
  render: (content, env) => <StaffContent name={content.name} visible={env.visible} />,
  command: (command, content) => command.kind === "save" && saveDoc("profile", content.name),
  // 关闭员工页前问一句：只问这个员工的未保存修改（§4.26「关闭」；每个员工一个员工页，V1 评审 U1）。
  canClose: (content) => confirmDiscard(content.name),
};
