// 左栏：在岗实例 + 员工两节（PLAN §4.8 / §4.14）。
//
// 两节的行都能拖动、Alt+↑/↓ 调序，顺序各存一个 cookie（`rowOrder.ts`）。右键菜单只有一份：
// 两节都往 `onMenu` 里塞请求，菜单本体在这里渲染，同一时间最多开一个。

import { type ReactNode, useCallback, useState } from "react";
import type { Deferred } from "../api/client";
import type { Instances, LintFinding, StaffSummary } from "../api/types";
import { ContextMenu, type MenuRequest } from "./ContextMenu";
import { InstancesPane } from "./Instances";
import { StaffList } from "./StaffList";
import { useInstOrder, useStaffOrder } from "./useRowOrder";

export interface AsideProps {
  instances: Instances | null;
  error: Deferred | null;
  staffNames: string[];
  staffTitles: ReadonlyMap<string, string>;
  selected: string | null;
  staff: StaffSummary[] | null;
  visible: StaffSummary[];
  lint: LintFinding[];
  onTerminal: (address: string) => void;
  /** 右键「打开档案」：选中这个员工。 */
  onOpenProfile: (name: string) => void;
  /** 右键「编辑档案」：选中并切到档案标签。 */
  onEdit: (name: string) => void;
}

export function Aside({
  instances,
  error,
  staffNames,
  staffTitles,
  selected,
  staff,
  visible,
  lint,
  onTerminal,
  onOpenProfile,
  onEdit,
}: AsideProps): ReactNode {
  const [menu, setMenu] = useState<MenuRequest | null>(null);
  const closeMenu = useCallback(() => setMenu(null), []);
  const [instOrder, moveInst] = useInstOrder();
  const [staffOrder, moveStaff] = useStaffOrder((staff ?? []).map((entry) => entry.name));

  return (
    <>
      <InstancesPane
        instances={instances}
        error={error}
        staffNames={staffNames}
        staffTitles={staffTitles}
        selected={selected}
        onTerminal={onTerminal}
        onOpenProfile={onOpenProfile}
        onMenu={setMenu}
        order={instOrder}
        onMove={moveInst}
      />
      <StaffList
        staff={staff}
        visible={visible}
        selected={selected}
        lint={lint}
        onSelect={onOpenProfile}
        onEdit={onEdit}
        order={staffOrder}
        onMove={moveStaff}
        onMenu={setMenu}
      />
      {menu === null ? null : <ContextMenu menu={menu} onClose={closeMenu} />}
    </>
  );
}
