// 左栏宽度（PLAN §4.14）：拖动条、方向键改宽度，存 cookie。
//
// 存 cookie 不存 localStorage：桌面外壳每次 `--port 0` 换端口，换了源 localStorage 就读不到
// （和终端设置、界面语言同一个理由）。
//
// 纯逻辑，`web-test` 直接测。

/** 默认宽度（px），也是双击拖动条恢复的值。 */
export const ASIDE_DEFAULT = 280;
/** 最窄（px）：再窄实例行的名字就只剩省略号。 */
export const ASIDE_MIN = 180;
/** 最宽占视口的比例：右侧至少留一半给终端和文档。 */
export const ASIDE_MAX_RATIO = 0.5;
/** 方向键一步（px）；按住 Shift 一步是它的 4 倍。 */
export const ASIDE_KEY_STEP = 16;
export const ASIDE_COOKIE = "crew-aside-w";

/** 视口宽度下允许的最大宽度；视口太窄时不低于最小宽度。 */
export function maxWidth(viewport: number): number {
  return Math.max(ASIDE_MIN, Math.floor(viewport * ASIDE_MAX_RATIO));
}

/** 把宽度夹进 [最小, 最大]，取整。 */
export function clampWidth(width: number, viewport: number): number {
  if (!Number.isFinite(width)) return ASIDE_DEFAULT;
  return Math.min(Math.max(Math.round(width), ASIDE_MIN), maxWidth(viewport));
}

/** cookie 里的值 → 宽度；没有或坏了就是默认宽度。不按视口夹（视口会变，显示时再夹）。 */
export function parseWidth(raw: string | null): number {
  if (raw === null || !/^\d{1,5}$/.test(raw)) return ASIDE_DEFAULT;
  const width = Number(raw);
  return width < ASIDE_MIN ? ASIDE_MIN : width;
}

/** 写回 cookie 的值；默认宽度时为 `null`（删掉 cookie）。 */
export function serializeWidth(width: number): string | null {
  return width === ASIDE_DEFAULT ? null : String(Math.round(width));
}

/** 拖动条上的按键 → 新宽度；不是它管的键返回 `null`。 */
export function keyWidth(key: string, shift: boolean, width: number, viewport: number): number | null {
  const step = shift ? ASIDE_KEY_STEP * 4 : ASIDE_KEY_STEP;
  switch (key) {
    case "ArrowLeft":
      return clampWidth(width - step, viewport);
    case "ArrowRight":
      return clampWidth(width + step, viewport);
    case "Home":
      return ASIDE_MIN;
    case "End":
      return maxWidth(viewport);
    case "Enter":
      return clampWidth(ASIDE_DEFAULT, viewport);
    default:
      return null;
  }
}
