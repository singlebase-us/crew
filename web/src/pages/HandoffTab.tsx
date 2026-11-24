// 交接标签（PLAN §4.9）：编辑当前项目的那份交接。
//
// 编辑器、工具栏、保存（If-Match）、清空（旧内容改名为 `.prev.md`）、409 时的「重新载入 /
// 查看差异 / 用我的版本覆盖」都在 `widgets/DocPane` 里，档案页用的是同一份实现；
// 这里只把「哪个员工、上限多少、保存后刷新什么」交给面板，免得两条页面各写一份保存流程。
//
// 稳定句柄（verify-crew 的 handoff 旅程）由 DocPane 提供：`.cm-content`、`#save-btn`、
// `#doc-count`、按钮文本「清空…」，确认框里「清空」，toast `交接已保存` / `交接已清空`。
// 档案与交接两个编辑器同时挂在 DOM 里，`.cm-content` 会命中两个：选择器要带
// `.cm-host[data-kind="handoff"]` 前缀（`#save-btn` / `#doc-count` 只挂在可见面板上）。

import type { Meta, StaffDetail } from "../api/types";
import { DocPane } from "../widgets/DocPane";

export interface HandoffTabProps {
  detail: StaffDetail;
  meta: Meta | null;
  /** 保存 / 清空成功后：刷新员工详情与 lint。 */
  onChanged: () => void;
  /** 这个标签现在是否可见（两个编辑面板常驻，句柄只挂在可见的那个上）。 */
  active: boolean;
}

export function HandoffTab({ detail, meta, onChanged, active }: HandoffTabProps) {
  return (
    <DocPane
      kind="handoff"
      staff={detail.name}
      limit={meta?.limits.handoff_chars ?? null}
      onChanged={onChanged}
      active={active}
    />
  );
}
