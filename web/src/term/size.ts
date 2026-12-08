// 终端尺寸：服务端尺寸帧的解析、面板量出来的行列的钳制、发给服务端的尺寸消息（PLAN §4.23）。
// 单独一个纯函数模块：`web-test` 用 node 跑，不碰 DOM。

export interface Size {
  cols: number;
  rows: number;
}

/** 服务端只接受这个范围（`src/hc/stream.rs` 的 `MIN_COLS` 等），越界的握手是 400、消息被丢弃。 */
export const MIN_COLS = 20;
export const MAX_COLS = 500;
export const MIN_ROWS = 5;
export const MAX_ROWS = 300;

/** 服务端第一帧：`{"cols":80,"rows":24}`。 */
export function parseSize(text: string): Size | null {
  try {
    const value: unknown = JSON.parse(text);
    if (typeof value === "object" && value !== null) {
      const { cols, rows } = value as Partial<Size>;
      if (typeof cols === "number" && typeof rows === "number" && cols > 0 && rows > 0) {
        return { cols, rows };
      }
    }
  } catch {
    // 不是 JSON 的文本帧没有用途（文本帧只用来报尺寸），丢掉。
  }
  return null;
}

/**
 * 面板量出来的行列（`FitAddon.proposeDimensions()`）收进服务端接受的范围。
 * 面板还没排版（隐藏、宽高为 0）时量不出数，返回 `null`：这时不连接、不发尺寸。
 */
export function clampSize(proposed: Partial<Size> | undefined): Size | null {
  if (proposed === undefined) return null;
  const { cols, rows } = proposed;
  if (typeof cols !== "number" || typeof rows !== "number") return null;
  if (!Number.isFinite(cols) || !Number.isFinite(rows)) return null;
  return {
    cols: Math.min(MAX_COLS, Math.max(MIN_COLS, Math.floor(cols))),
    rows: Math.min(MAX_ROWS, Math.max(MIN_ROWS, Math.floor(rows))),
  };
}

export function sameSize(a: Size | null, b: Size | null): boolean {
  return a !== null && b !== null && a.cols === b.cols && a.rows === b.rows;
}

/** 尺寸消息：只有这两个键（接管消息见 `input.ts`），服务端别的一律不认。 */
export function sizeMessage(size: Size): string {
  return JSON.stringify({ cols: size.cols, rows: size.rows });
}

/** 服务端接受的 `history` 上限（PLAN §4.26 WB2）：超过它的、非整数的握手是 400。 */
export const MAX_HISTORY = 5000;
/** 老代码与测试里的名字：不传 `history` 时要用满上限。 */
export const HISTORY_LINES = MAX_HISTORY;

/**
 * 连回 serve 时要它补回的行数（PLAN §4.36.2 `terminal.scrollback`）：用户设得比服务端上限大时只要
 * 上限那么多，设得小就只要那么多——切回停放的标签页还能往上滚（用户 2026-11-30）。
 */
export function historyLines(scrollback: number): number {
  return Math.min(Math.max(0, Math.floor(scrollback)), MAX_HISTORY);
}

/**
 * 实时画面的地址：面板尺寸跟着握手走，attach 一开始就是这个尺寸；`history` 让 hc 把滚出屏幕的内容
 * 一并重放（单位是行，按握手的 `cols` 重排，见 PLAN §4.26 WB2 的实测）。
 */
export function streamPath(
  address: string,
  size: Size,
  history: number = HISTORY_LINES,
  extra: readonly [string, string][] = [],
): string {
  // `extra` 是握手时顺带告诉 hc 的显示参数（`display.ts` 的 `displayParams`）；`URLSearchParams` 把 `#` 编成 `%23`。
  const query = new URLSearchParams([
    ["cols", String(size.cols)],
    ["rows", String(size.rows)],
    ["history", String(history)],
    ...extra,
  ]);
  return `/api/terminals/${address}/ws?${query.toString()}`;
}
