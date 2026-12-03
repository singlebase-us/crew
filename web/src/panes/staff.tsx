// 员工页：整页内容（不分屏），每个员工一个（交互模型 v2 O2）。详情与小标签由 `StaffPage` 自己持有；Ctrl/⌘+S 经
// `save` 命令过来，交给这个员工的档案编辑器（`widgets/docSave`，只在这一页可见且在档案标签上时登记）。

import { useState } from "react";
import { StaffPage } from "../pages/StaffPage";
import { confirmDiscard } from "../widgets/dirty";
import { saveDoc } from "../widgets/docSave";
import { contentKey } from "../workspace/model/sheets";
import type { PaneKind } from "../workspace/registry";
import { usePaneDeps } from "./deps";
import { bufferedPages } from "./swap";

function StaffContent({ name, visible }: { name: string; visible: boolean }) {
  const { staff } = usePaneDeps();
  const { onDelete, onRename, ...rest } = staff;
  // 预览标签里换员工（同一个格子，内容从 A 换成 B）：B 先藏着载入，载入好之前一直显示 A，不出现「载入中」
  // 的空壳（逐帧截图实测原来有 2–3 帧）。每个员工各一个 `StaffPage`（按名字作 key），小标签等状态不串。
  const [shown, setShown] = useState(name);
  return (
    <>
      {bufferedPages(shown, name).map((page) => (
        <div key={page.key} className="page-buffer" hidden={!page.shown}>
          <StaffPage
            {...rest}
            name={page.key}
            visible={visible && page.shown}
            onReady={page.shown ? undefined : () => setShown(page.key)}
            onDelete={() => onDelete(page.key)}
            onRename={() => onRename(page.key)}
          />
        </div>
      ))}
    </>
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
