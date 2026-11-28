// 桌面外壳经 initialization_script 给员工页的只读数据（PLAN §4.12「设置页的运行位置」，
// `desktop/src/page.rs`）。员工页没有任何 Tauri IPC：外壳只放一份冻结的数据，
// 切换靠导航到同源的保留路径，由外壳的 on_navigation 拦下、取消，再打开选择页。
//
// 浏览器直接打开 serve 页面（调试用法）时没有这份数据，`desktopShell` 返回 null。

/** 与 `desktop/src/launch.rs` 的 `Location` 同形（serde tag = "kind"）。 */
export type RunLocation = { kind: "native" } | { kind: "wsl"; distro: string };

export interface DesktopShell {
  location: RunLocation;
  /** 外壳拦截的保留路径（`page::SWITCH_PATH`）。 */
  switch: string;
}

/** 外壳的保留路径前缀；不是这个前缀的值不导航过去，防止页面被引到别处。 */
const SWITCH_PREFIX = "/.crew-desktop/";

/** 校验外壳注入的值；形状不对就当作不在桌面 app 里。 */
export function desktopShell(value: unknown): DesktopShell | null {
  if (typeof value !== "object" || value === null) return null;
  const { location, switch: path } = value as Record<string, unknown>;
  if (typeof path !== "string" || !path.startsWith(SWITCH_PREFIX)) return null;
  if (typeof location !== "object" || location === null) return null;
  const { kind, distro } = location as Record<string, unknown>;
  if (kind === "native") return { location: { kind: "native" }, switch: path };
  if (kind === "wsl" && typeof distro === "string" && distro !== "") {
    return { location: { kind: "wsl", distro }, switch: path };
  }
  return null;
}

/** 当前窗口里外壳注入的数据；不在桌面 app 里时为 null。 */
export function currentDesktopShell(): DesktopShell | null {
  return desktopShell((globalThis as { __CREW_DESKTOP__?: unknown }).__CREW_DESKTOP__);
}
