// 左栏：在岗实例 + 员工两节（PLAN §4.8 / §4.14）。
//
// 两节的行都能拖动、Alt+↑/↓ 调序，顺序各存一个 cookie（`rowOrder.ts`）。右键菜单只有一份：
// 两节都往 `onMenu` 里塞请求，菜单本体在这里渲染，同一时间最多开一个。

import { type ReactNode, useCallback, useState } from "react";
import type { Deferred } from "../api/client";
import type { Instances, LintFinding, StaffSummary } from "../api/types";
import { ContextMenu, type MenuRequest } from "../widgets/ContextMenu";
import { type TermPlace } from "./focusRow";
import { type InstanceChanges, InstancesPane } from "./Instances";
import { StaffList } from "./StaffList";
import { useInstOrder, type StaffMove } from "./useRowOrder";
import type { Ending } from "./useOptimisticEnds";

export interface AsideProps {
  /**
   * 组头（根节点）的目录（用户 2026-12-02）：`term:<地址>` → cwd，还没有时为 `undefined` 就只显示 title。
   * 由 `App` 问 `/api/terminals/<地址>/cwd`（`shell/useRootDirs`）。
   */
  rootDirs: ReadonlyMap<string, string>;
  instances: Instances | null;
  error: Deferred | null;
  staffNames: string[];
  staffTitles: ReadonlyMap<string, string>;
  /** 员工名 → 档案里的 agent（`/api/staff`）：hc 还没认出新实例的 agent 时按它画图标（用户 2026-12-09）。 */
  staffAgents: ReadonlyMap<string, string>;
  selected: string | null;
  /** 工作区聚焦的终端地址：左栏圈这一行（用户 2026-12-02）。 */
  focus: string | null;
  /** 这个地址该圈哪一节的行（唯一一行）。 */
  focusPlace: TermPlace | null;
  staff: StaffSummary[] | null;
  visible: StaffSummary[];
  lint: LintFinding[];
  onTerminal: (address: string) => void;
  /** 右键「向右 / 向下分屏打开」。 */
  onSplit: (address: string, where: "right" | "down") => void;
  /** 右键「新标签页打开」。 */
  onOpenTab: (address: string) => void;
  /** 工作区里已经打开的终端（内容键 `term:<地址>`）：行上打「已打开」标记。 */
  openKeys: ReadonlySet<string>;
  /** 右键「打开档案」：选中这个员工。 */
  onOpenProfile: (name: string) => void;
  /** 右键「编辑档案」：选中并切到档案标签。 */
  onEdit: (name: string) => void;
  /** 右键「删除…」：打开删除确认弹层（`DeleteDialog` 由 `App` 渲染，员工页用同一个）。 */
  onDelete: (name: string) => void;
  /** 一个员工都没有时空状态里的「新建 Commander」（`App` 发招聘请求）；`creating` 时按钮禁用。 */
  onCreateCommander: () => void;
  creatingCommander: boolean;
  /**
   * 「员工」一节的顺序（`useStaffOrder` 在 `App` 里：删除成功后要顺手清掉 cookie 里的名字）。
   */
  order: string[];
  onMove: StaffMove;
  /**
   * 结束了一个终端：`ended` 是这次一起结束的地址（含被连带结束的下级），`App` 用它重读在岗
   * 列表，并在正开着这些终端页时回空状态。
   */
  onEnded: (ended: readonly string[]) => void;
  /** 正在结束的终端（用户 2026-11-30）：左栏渲染时把它们的行 / 子树过滤掉。 */
  ending: Ending;
  /** 改好了一个显示名（`crew.alias`）：`App` 重读在岗列表，左栏立刻换成新名字。 */
  onRenamed: () => void;
  /** 实例行的改动徽标与右键「Changes」（crew-rs#327）。 */
  changes: InstanceChanges;
  /** 「招聘…」（在「员工档案」一节的标题行）。 */
  onHire: () => void;
}

export function Aside({
  rootDirs,
  instances,
  error,
  staffNames,
  staffTitles,
  staffAgents,
  selected,
  focus,
  focusPlace,
  staff,
  visible,
  lint,
  onTerminal,
  onSplit,
  onOpenTab,
  openKeys,
  onOpenProfile,
  onEdit,
  onDelete,
  onCreateCommander,
  creatingCommander,
  order,
  onMove,
  onEnded,
  ending,
  onRenamed,
  changes,
  onHire,
}: AsideProps): ReactNode {
  const [menu, setMenu] = useState<MenuRequest | null>(null);
  const closeMenu = useCallback(() => setMenu(null), []);
  const [instOrder, moveInst] = useInstOrder();

  return (
    <>
      <InstancesPane
        rootDirs={rootDirs}
        instances={instances}
        error={error}
        staffNames={staffNames}
        staffTitles={staffTitles}
        staffAgents={staffAgents}
        focus={focus}
        focusPlace={focusPlace}
        onTerminal={onTerminal}
        onSplit={onSplit}
        onOpenTab={onOpenTab}
        openKeys={openKeys}
        onOpenProfile={onOpenProfile}
        onMenu={setMenu}
        order={instOrder}
        onMove={moveInst}
        onEnded={onEnded}
        ending={ending}
        onRenamed={onRenamed}
        changes={changes}
      />
      <StaffList
        staff={staff}
        visible={visible}
        selected={selected}
        lint={lint}
        onSelect={onOpenProfile}
        onEdit={onEdit}
        onDelete={onDelete}
        onCreateCommander={onCreateCommander}
        onHire={onHire}
        creatingCommander={creatingCommander}
        order={order}
        onMove={onMove}
        onMenu={setMenu}
      />
      {menu === null ? null : <ContextMenu menu={menu} onClose={closeMenu} />}
    </>
  );
}
