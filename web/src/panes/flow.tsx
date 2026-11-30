// 协作图：分屏面板里的内容。Esc 退出铺满经 `escape` 命令过来（全局按键只在 `keys/` 分发）。

import { exitFullscreen } from "../flow/fullscreen";
import { FlowPage } from "../pages/FlowPage";
import { contentKey } from "../workspace/model/sheets";
import type { PaneKind } from "../workspace/registry";
import { usePaneDeps } from "./deps";

function FlowContent() {
  const { flow } = usePaneDeps();
  return <FlowPage {...flow} />;
}

export const flowPane: PaneKind<"flow"> = {
  kind: "flow",
  placement: "pane",
  key: contentKey,
  render: () => <FlowContent />,
  command: (command) => command.kind === "escape" && exitFullscreen(),
};
