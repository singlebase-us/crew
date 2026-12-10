/**
 * 侧栏切换前焦点应交给谁：按钮跟随替换按钮，栏内控件 / 宽度手柄转交内容，其余保持。左栏（`toggleId` 默认
 * `aside-toggle`）与右栏（`rail-toggle`，crew-rs#327）共用；`inPanel` 指焦点在要切换的那一栏里。
 */
export function focusBeforeCollapse(
  collapsing: boolean,
  active: { id: string; inPanel: boolean; onHandle: boolean } | null,
  toggleId = "aside-toggle",
): "content" | "toggle" | "keep" {
  if (active === null) return "keep";
  if (active.id === toggleId) return "toggle";
  if (!collapsing) return "keep";
  return active.inPanel || active.onHandle ? "content" : "keep";
}
