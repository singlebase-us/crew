// 右侧侧栏的宽度与开合（crew-rs#327，ADR 0011 §3.11）：规则照左栏（`asideWidth.ts`），数字不同；存界面偏好
// （`i18n/prefs.ts`，键 `crew-rail-w` / `crew-rail-open`），不进工作区布局那条偏好。纯逻辑，`web-test` 直接测。

/** 默认宽度（px），也是双击拖动条恢复的值。 */
export const RAIL_DEFAULT = 360;
/** 最窄（px）：再窄文件路径就只剩文件名的一半。 */
export const RAIL_MIN = 260;
/** 最宽：720 px，且不超过视口的一半。 */
export const RAIL_MAX = 720;
export const RAIL_MAX_RATIO = 0.5;
/** 方向键一步（px）；按住 Shift 一步是它的 4 倍。 */
export const RAIL_KEY_STEP = 16;
export const RAIL_WIDTH_KEY = "crew-rail-w";
export const RAIL_OPEN_KEY = "crew-rail-open";
/** 比这更窄时侧栏改为盖在主区上（不挤压分屏）。和 `app.css` 的 `@media (max-width: 899px)` 一致。 */
export const RAIL_OVERLAY_BELOW = 900;

export function railMax(viewport: number): number {
  return Math.max(RAIL_MIN, Math.min(RAIL_MAX, Math.floor(viewport * RAIL_MAX_RATIO)));
}

export function clampRail(width: number, viewport: number): number {
  if (!Number.isFinite(width)) return RAIL_DEFAULT;
  return Math.min(Math.max(Math.round(width), RAIL_MIN), railMax(viewport));
}

/** 存下来的值 → 宽度；没有或坏了就是默认宽度。不按视口夹（视口会变，显示时再夹）。 */
export function parseRailWidth(raw: string | null): number {
  if (raw === null || !/^\d{1,5}$/.test(raw)) return RAIL_DEFAULT;
  return Math.max(RAIL_MIN, Number(raw));
}

/** 拖动条上的按键 → 新宽度。拖动条在侧栏左缘：← 变宽、→ 变窄（同指针方向）。不是它管的键返回 `null`。 */
export function railKeyWidth(key: string, shift: boolean, width: number, viewport: number): number | null {
  const step = shift ? RAIL_KEY_STEP * 4 : RAIL_KEY_STEP;
  switch (key) {
    case "ArrowLeft":
      return clampRail(width + step, viewport);
    case "ArrowRight":
      return clampRail(width - step, viewport);
    case "Home":
      return RAIL_MIN;
    case "End":
      return railMax(viewport);
    case "Enter":
      return clampRail(RAIL_DEFAULT, viewport);
    default:
      return null;
  }
}

/**
 * 开合：默认收起，窗口再宽也不自动展开（用户 2026-12-09 拍板，取代 ADR 0011 §3.11「宽窗口首次展开」）；用户开 / 关过
 * 一次（存了 `"1"` / `"0"`）就一律听它。
 */
export function railOpenAtStart(raw: string | null): boolean {
  return raw === "1";
}

/** 聚焦的内容里和右侧侧栏有关的部分：只认终端格（`term`）的地址；其余内容（设置、员工页、协作图、整页改动页）为 `null`。 */
export interface FocusedContent {
  kind: string;
  address?: string;
}

/**
 * 右侧侧栏显示哪个实例（用户 2026-12-09：「粘住上一个 agent」，取代「跟随焦点」）：
 * - 聚焦的是 agent 实例的终端（`agents` 里有它的地址）：换成它；
 * - 聚焦的是别的（网页 shell、设置、员工档案、协作图、整页改动页、空工作区）：保持上一个 agent 不变；
 * - 上一个 agent 已经不在了（终端退出，`agents` 里没有它了）：回到 `null`，侧栏显示没有实例时的样子（项目汇总）；
 * - 启动后还没聚焦过任何 agent：`null`。
 * worktree 被删了但终端还在：地址照旧留着，侧栏按「worktree 已删除」显示（那是改动列表里的状态，不归这里管）。
 */
export function railSubject(previous: string | null, focused: FocusedContent | null, agents: ReadonlySet<string>): string | null {
  if (focused !== null && focused.kind === "term" && focused.address !== undefined && agents.has(focused.address)) return focused.address;
  return previous !== null && agents.has(previous) ? previous : null;
}
