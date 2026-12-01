// 拖拽的载荷（WK5）：纯数据编解码 + 落点在面板哪一侧。视图只负责把它塞进 `DataTransfer`、再交回来。
//
// 没有拖拽库（PLAN §2）：用 HTML5 拖放，`dataTransfer` 里放一段 JSON；不同来源用不同的 MIME 类型区分，
// 落点先看类型决定接不接、再看坐标决定拆哪一侧。

import type { Rect, Side } from "./tree.ts";

/** 拖的是左栏的一行（终端或 shell）：落到面板上就在那儿打开它。 */
export interface RowDrag {
  kind: "row";
  address: string;
}

/** 拖的是一格面板的标题栏：落到另一格上就搬过去。 */
export interface PaneDrag {
  kind: "pane";
  sheetId: string;
  leafId: string;
}

export type DragPayload = RowDrag | PaneDrag;

/** 左栏行 / 面板 / 标签页各自的类型名（`dataTransfer.types` 里认这个）。 */
export const ROW_TYPE = "application/x-crew-row";
export const PANE_TYPE = "application/x-crew-pane";
export const SHEET_TYPE = "application/x-crew-sheet";

/** 这份载荷用哪个类型名带走。 */
export function dragType(payload: DragPayload): string {
  return payload.kind === "row" ? ROW_TYPE : PANE_TYPE;
}

/** 载荷 → `dataTransfer` 里存的字符串。 */
export function encodeDrag(payload: DragPayload): string {
  return JSON.stringify(payload);
}

/** `dataTransfer` 里的字符串 → 载荷；不认识的、缺字段的都回 `null`（跨窗口、旧版本的数据都别让它炸）。 */
export function decodeDrag(text: string | null | undefined): DragPayload | null {
  if (text === null || text === undefined || text === "") return null;
  let value: unknown;
  try {
    value = JSON.parse(text);
  } catch {
    return null;
  }
  if (typeof value !== "object" || value === null) return null;
  const record = value as Record<string, unknown>;
  const kind = record["kind"];
  if (kind === "row") {
    const address = record["address"];
    return typeof address === "string" && address !== "" ? { kind: "row", address } : null;
  }
  if (kind === "pane") {
    const sheetId = record["sheetId"];
    const leafId = record["leafId"];
    return typeof sheetId === "string" && sheetId !== "" && typeof leafId === "string" && leafId !== ""
      ? { kind: "pane", sheetId, leafId }
      : null;
  }
  return null;
}

/** `dataTransfer.types` 里有没有这个类型（拖动过程中的 `dragover` 只能看类型，读不到数据）。 */
export function carries(types: readonly string[], type: string): boolean {
  return types.includes(type);
}

/**
 * 落点在面板的哪一侧：取离得最近的那条边，所以拖到右边缘就拆在右边、拖到左上角就拆在左上。
 * 距离一样时（正好在正中间）按 左 → 右 → 上 → 下 的顺序定，保证同一个落点每次都拆同一边。
 */
export function dropSide(box: Rect, at: { x: number; y: number }): Side {
  const left = at.x - box.x;
  const right = box.x + box.w - at.x;
  const up = at.y - box.y;
  const down = box.y + box.h - at.y;
  const nearest = Math.min(left, right, up, down);
  if (nearest === left) return "left";
  if (nearest === right) return "right";
  return nearest === up ? "up" : "down";
}

/**
 * 拖着第 `from` 个标签页、指针停在第 `over` 个标签页上（`after` = 落在它右半边）时，松手后这一页该排第几。
 * 下标是「拖走以后再插入」的位次：被拖走的那一页不再占位，所以从前往后拖时目标位次要减一。
 */
export function dropIndex(from: number, over: number, after: boolean): number {
  if (from < 0 || over < 0 || from === over) return from;
  const shift = from < over ? 1 : 0;
  return after ? over - shift + 1 : over - shift;
}
