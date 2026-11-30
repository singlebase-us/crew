// 协作图：分屏面板里的内容（用户 2026-11-30 Q2=B：可以和终端并排）。Esc 退出铺满经 `escape` 命令过来
// （全局按键只在 `keys/` 分发）。

import { useEffect } from "react";
import { exitFullscreen } from "../flow/fullscreen";
import { useT } from "../i18n/I18nProvider";
import { FlowPage } from "../pages/FlowPage";
import { contentKey } from "../workspace/model/sheets";
import type { PaneEnv, PaneKind } from "../workspace/registry";
import { usePaneDeps } from "./deps";

function FlowContent({ env }: { env: PaneEnv }) {
  const t = useT();
  const { flow } = usePaneDeps();
  const name = t("Team flow");
  const { setTitle } = env;
  useEffect(() => {
    setTitle({ name, hint: null, cwd: null, status: null, shell: false, closes: "detach" });
  }, [name]);
  return <FlowPage {...flow} />;
}

export const flowPane: PaneKind<"flow"> = {
  kind: "flow",
  placement: "pane",
  key: contentKey,
  render: (_content, env) => <FlowContent env={env} />,
  command: (command) => command.kind === "escape" && exitFullscreen(),
};
