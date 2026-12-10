// 左栏实例行上的改动徽标（ADR 0011 §3.1）：未提交的改动文件数，0 不显示（用户 2026-12-09：只看本分支自己，不比
// 别的分支，所以没有 ↑↓）。徽标是按钮：点它在主区开
// 这个实例的整页改动页，不触发行自己的单击（开终端）、双击（改名）；`title` / `aria-label` 是完整句子。

import { FileDiff } from "lucide-react";
import type { ChangesSummary } from "../api/types";
import { useT } from "../i18n/I18nProvider";
import { badgeSentence, summaryBadge } from "./model";
import { Hint } from "../widgets/Tooltip";

export interface ChangesBadgeProps {
  summary: ChangesSummary | undefined;
  /** 给人看的实例名（读屏念「谁的改动」）。 */
  name: string;
  onOpen: () => void;
}

export function ChangesBadge({ summary, name, onOpen }: ChangesBadgeProps) {
  const t = useT();
  const files = summaryBadge(summary);
  if (files === null) return null;
  const sentence = badgeSentence(files, t);
  return (
    <Hint label={t("{changes}. Click to open the changes.", { changes: sentence })}>
      <button
        type="button"
        className="chg-badge"
        aria-label={t("Changes of {name}: {changes}", { name, changes: sentence })}
        onClick={(event) => {
          event.stopPropagation();
          onOpen();
        }}
        onDoubleClick={(event) => event.stopPropagation()}
      >
        <FileDiff size={11} aria-hidden="true" />
        {files}
      </button>
    </Hint>
  );
}
