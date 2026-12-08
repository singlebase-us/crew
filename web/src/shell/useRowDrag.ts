// 左栏行的拖动调序（用户 2026-11-30）：原生 HTML5 拖放，不引依赖。
//
// 行的身份是「键」（员工名、实例名或地址），落点是「放到哪一行的前面 / 后面」。`group` 用来
// 限制跨组：在岗树只能在同一上级下调序，组不同就既不画落点、也不允许放下。
//
// 键盘调序（Alt+↑/↓）不走这里：它直接调 `onMove`，见 Instances / StaffList 的行。
//
// WK5：同一行还能拖到工作区的面板上（在那儿打开这个终端）。调序的键在 React 状态里，所以另放一份
// `ROW_TYPE` 载荷到 `dataTransfer`，让工作区那边的落点读得到；拖出去时本组的落点自然没有。

import { type DragEvent, useRef, useState } from "react";
import { encodeDrag, ROW_TYPE } from "../workspace/model/drag.ts";

export interface DragRowHandlers {
  draggable: boolean;
  onDragStart: (event: DragEvent<HTMLElement>) => void;
  onDragOver: (event: DragEvent<HTMLElement>) => void;
  onDragLeave: (event: DragEvent<HTMLElement>) => void;
  onDrop: (event: DragEvent<HTMLElement>) => void;
  onDragEnd: () => void;
}

export interface RowDrag {
  /** 正在拖的行的键（给它加 `.dragging`）。 */
  dragging: string | null;
  /** 当前落点：哪一行的前 / 后。 */
  drop: { key: string; after: boolean } | null;
  /**
   * 这一行该挂的拖放属性。`present` 是同一组当前的键（写回 cookie 时用它清掉失效的名字）；
   * `enabled` 为假的行不可拖；组头没有上级终端也能参与组头排序。`open` 是要拖到工作区时带的地址
   * （组头有上级时带上，员工行没有地址就不带）。
   */
  row: (
    key: string,
    group: string,
    present: readonly string[],
    enabled?: boolean,
    open?: { address: string } | null,
  ) => DragRowHandlers;
}

export type DragMove = (
  group: string,
  present: readonly string[],
  moving: string,
  target: string,
  after: boolean,
) => void;

export function useRowDrag(onMove: DragMove): RowDrag {
  const [dragging, setDragging] = useState<{ key: string; group: string } | null>(null);
  const [drop, setDrop] = useState<{ key: string; after: boolean } | null>(null);
  const current = useRef<{
    key: string;
    group: string;
    present: readonly string[];
  } | null>(null);

  const clear = () => {
    current.current = null;
    setDragging(null);
    setDrop(null);
  };

  const placedAfter = (event: DragEvent<HTMLElement>): boolean => {
    const rect = event.currentTarget.getBoundingClientRect();
    return event.clientY > rect.top + rect.height / 2;
  };

  const row = (
    key: string,
    group: string,
    present: readonly string[],
    enabled = true,
    open: { address: string } | null = null,
  ): DragRowHandlers => ({
    draggable: enabled,
    onDragStart: (event) => {
      current.current = { key, group, present };
      setDragging({ key, group });
      event.dataTransfer.effectAllowed = "move";
      // Firefox 不设数据就不开始拖；内容本身不用（键在 React 状态里）。
      event.dataTransfer.setData("text/plain", key);
      if (open !== null) event.dataTransfer.setData(ROW_TYPE, encodeDrag({ kind: "row", address: open.address }));
      event.stopPropagation();
    },
    onDragOver: (event) => {
      const from = current.current;
      if (from === null || from.group !== group || from.key === key) return;
      event.preventDefault();
      event.stopPropagation();
      event.dataTransfer.dropEffect = "move";
      const after = placedAfter(event);
      setDrop((previous) =>
        previous !== null && previous.key === key && previous.after === after ? previous : { key, after },
      );
    },
    onDragLeave: (event) => {
      if (event.currentTarget.contains(event.relatedTarget as Node | null)) return;
      setDrop((previous) => (previous !== null && previous.key === key ? null : previous));
    },
    onDrop: (event) => {
      event.preventDefault();
      event.stopPropagation();
      const from = current.current;
      const after = placedAfter(event);
      clear();
      if (from === null || from.group !== group || from.key === key) return;
      onMove(group, from.present, from.key, key, after);
    },
    onDragEnd: clear,
  });

  return { dragging: dragging?.key ?? null, drop, row };
}
