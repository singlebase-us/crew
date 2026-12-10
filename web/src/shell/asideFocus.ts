/** 左栏切换前焦点应交给谁：按钮跟随替换按钮，左栏/手柄转交内容，其余保持。 */
export function focusBeforeCollapse(
  collapsing: boolean,
  active: { id: string; inAside: boolean; onHandle: boolean } | null,
): "content" | "toggle" | "keep" {
  if (active === null) return "keep";
  if (active.id === "aside-toggle") return "toggle";
  if (!collapsing) return "keep";
  return active.inAside || active.onHandle ? "content" : "keep";
}
