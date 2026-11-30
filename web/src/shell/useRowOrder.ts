// 行顺序的 cookie 读写（纯逻辑在 `rowOrder.ts`，理由也写在那里）。
//
// 和左栏宽度（`AsideHandle.tsx`）一样用 `document.cookie`：桌面外壳每次换端口，源就变了。

import { useCallback, useState } from "react";
import { readCookie } from "../i18n/core";
import {
  INST_ORDER_COOKIE,
  STAFF_ORDER_COOKIE,
  arrange,
  dropFromOrder,
  moveRelative,
  parseGroups,
  parseOrder,
  serializeGroups,
  serializeOrder,
} from "./rowOrder";

function storeCookie(name: string, value: string | null): void {
  document.cookie =
    value === null
      ? `${name}=; Path=/; SameSite=Strict; Max-Age=0`
      : `${name}=${value}; Path=/; SameSite=Strict; Max-Age=31536000`;
}

/** 员工列表的顺序（已按 cookie 排好）和「把 `moving` 挪到 `target` 前后」的函数。 */
export type StaffMove = (moving: string, target: string, after: boolean) => void;

/**
 * 员工列表的顺序（已按 cookie 排好）、「把 `moving` 挪到 `target` 前后」的函数，以及
 * `forget(name)`（员工被删除后清掉 cookie 里的残留）。
 */
export function useStaffOrder(
  present: readonly string[],
): [string[], StaffMove, (name: string) => void] {
  const [order, setOrder] = useState(() => parseOrder(readCookie(document.cookie, STAFF_ORDER_COOKIE)));
  const move = useCallback<StaffMove>(
    (moving: string, target: string, after: boolean) => {
      setOrder((previous) => {
        const next = moveRelative(previous, present, moving, target, after);
        storeCookie(STAFF_ORDER_COOKIE, serializeOrder(next));
        return next;
      });
    },
    [present],
  );
  const forget = useCallback((name: string) => {
    setOrder((previous) => {
      const next = dropFromOrder(previous, name);
      // 本来就没记过：不白写一次 cookie。
      if (next.length === previous.length) return previous;
      storeCookie(STAFF_ORDER_COOKIE, serializeOrder(next));
      return next;
    });
  }, []);
  return [arrange(order, present), move, forget];
}

export type InstMove = (
  group: string,
  present: readonly string[],
  moving: string,
  target: string,
  after: boolean,
  groups: readonly string[],
) => void;

/**
 * 在岗树每组（同一个上级）一份顺序。`move` 要把这一组当前在场的键和所有组的键都传进来：
 * 写回时顺手清掉已经不存在的实例和组（`arrange` / `groups`）。
 */
export function useInstOrder(): [Map<string, string[]>, InstMove] {
  const [groups, setGroups] = useState(() => parseGroups(readCookie(document.cookie, INST_ORDER_COOKIE)));
  const move = useCallback<InstMove>((group, present, moving, target, after, live) => {
    setGroups((previous) => {
      const next = new Map<string, string[]>();
      for (const [key, items] of previous) {
        if (live.includes(key)) next.set(key, items);
      }
      next.set(group, moveRelative(previous.get(group) ?? [], present, moving, target, after));
      storeCookie(INST_ORDER_COOKIE, serializeGroups(next));
      return next;
    });
  }, []);
  return [groups, move];
}
