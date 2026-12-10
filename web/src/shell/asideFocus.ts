/**
 * 侧栏切换前焦点应交给谁：按钮跟随替换按钮，栏内控件 / 宽度手柄转交内容，其余保持。左栏（`toggleIds` 默认
 * `aside-toggle`）与右栏（`rail-toggle`、`rail-branch`，crew-rs#327）共用；`inPanel` 指焦点在要切换的那一栏里。
 *
 * `pointer`：这次是鼠标点的（`keys/inputModality.ts`）。点开关按钮之后焦点交回内容，不留焦点框（crew-rs#435，
 * 同左栏行的 `focusContent`）；键盘按的照旧跟到替换按钮上，Tab 还能接着走。
 */
export function focusBeforeCollapse(
  collapsing: boolean,
  active: { id: string; inPanel: boolean; onHandle: boolean } | null,
  toggleIds: string | readonly string[] = "aside-toggle",
  pointer = false,
): "content" | "toggle" | "keep" {
  if (active === null) return "keep";
  const toggles = typeof toggleIds === "string" ? [toggleIds] : toggleIds;
  if (toggles.includes(active.id)) return pointer ? "content" : "toggle";
  if (!collapsing) return "keep";
  return active.inPanel || active.onHandle ? "content" : "keep";
}
