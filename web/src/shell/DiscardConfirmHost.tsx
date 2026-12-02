// 「有未保存的修改，放弃吗？」的应用内确认框（`widgets/dirty` 的 confirmDiscard 通过它弹框）。
//
// 挂在 App 里、只挂一个：confirmDiscard 在任意事件处理器里调用（切员工、切页面、删除员工），
// 弹框本身要用 React 渲染，所以由这里在挂载时把弹框函数登记给 dirty 模块。

import { useEffect } from "react";
import { useT } from "../i18n/I18nProvider";
import { setDiscardAsker } from "../widgets/dirty";
import { useConfirm } from "./Dialog";

export function DiscardConfirmHost() {
  const t = useT();
  const [element, confirm] = useConfirm();

  useEffect(() => {
    setDiscardAsker((labels, owner) =>
      confirm({
        title: t("Unsaved changes"),
        // 按员工问时写明是谁的（每个员工一个员工页，V1 评审 U1）。
        message:
          owner === null
            ? t("Unsaved changes in {labels}. Discard them?", { labels: labels.join(t(", ")) })
            : t("Unsaved changes in {labels} of {owner}. Discard them?", { labels: labels.join(t(", ")), owner }),
        okLabel: t("Discard my changes"),
        cancelLabel: t("Cancel (keep editing)"),
        danger: true,
      }),
    );
    return () => setDiscardAsker(null);
  }, [confirm, t]);

  return <>{element}</>;
}
