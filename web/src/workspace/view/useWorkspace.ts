// 工作区状态（PLAN §4.26）：工作区为准，地址栏只是它的镜像（`App` 负责两边同步）。左栏、协作图、地址栏
// 都发「打开」意图；布局存 cookie `crew-ws-<项目根的 FNV-1a>`，刷新后还原。
//
// 会话的生命周期由模型驱动（架构评审 W1）：每次提交之后比较上一份和这一份工作区，从模型里消失的内容交给
// 它的 `PaneKind.dispose`。放在 effect 里，所以在子组件（面板）的 effect 之后跑：同一个格子换终端时，
// 新会话先挂上、接手 xterm，旧会话才被结束。

import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { readCookie } from "../../i18n/core";
import { cookieName as nameFor, deserialize, serialize } from "../model/serialize.ts";
import {
  activate,
  close,
  closeSheet,
  closeTerminals,
  cycle,
  EMPTY_WORKSPACE,
  focusPane,
  type LiveTerminal,
  movePane,
  movePaneToSheet,
  moveSheet,
  open,
  type OpenIntent,
  commitPreview,
  renameSheet,
  rebind,
  setPinned,
  removedContents,
  setSplitRatio,
  shiftPane,
  type Workspace,
} from "../model/sheets.ts";
import type { Side, SplitPath } from "../model/tree.ts";
import { paneDispose } from "../registry.ts";

export interface WorkspaceApi {
  ws: Workspace;
  /** cookie 读过了（或者确定读不到）：地址栏的初始内容这时才打开，免得被恢复出来的布局盖掉。 */
  ready: boolean;
  /** 恢复出来的布局已经生效（没有 cookie 时也为真）：按名接回要等到这时，不然对的是空工作区。 */
  restored: boolean;
  open(intent: OpenIntent): void;
  focus(leafId: string): void;
  close(leafId: string): void;
  /** 关掉整个标签页（标签上的 ×）：里面的内容由 `removedContents` → `dispose` 结束。 */
  closeSheet(sheetId: string): void;
  /** 给标签页改名（用户 2026-12-02）：空名字回到自动名字，写进 cookie。 */
  renameSheet(sheetId: string, title: string | null): void;
  /** 固定 / 取消固定（用户 2026-12-02）：固定页排到最左一组、不能被关掉。 */
  setPinned(sheetId: string, pinned: boolean): void;
  /** 这一页被编辑/输入过：预览标签转常驻（用户 2026-12-02）。 */
  commitPreview(sheetId: string): void;
  /** 点标签：它成为当前标签页。 */
  activate(sheetId: string): void;
  /** `Ctrl+Tab` / `Ctrl+Shift+Tab`。 */
  cycle(step: 1 | -1): void;
  closeTerminals(addresses: readonly string[]): void;
  /** 拖分隔条：`done` 为假时只改内存，为真（松手）时才写 cookie。 */
  setRatio(sheetId: string, path: SplitPath, ratio: number, min: number, done: boolean): void;
  /** 恢复之后对一遍在线终端：按名接回，返回接不回的地址。 */
  rebind(live: readonly LiveTerminal[]): string[];
  /** 拖标题栏落到另一格上（WK5）：同一页内是换位置，跨页是搬过去。 */
  movePane(leafId: string, toSheetId: string, intoLeafId: string, side: Side): void;
  /** 把一格挪进另一个标签页（拖到标签上、右键「移到上一个 / 下一个标签页」）。 */
  movePaneToTab(leafId: string, sheetId: string): void;
  /** 拖标签页、右键或 `Alt+←/→`：把它放到第 `at` 位。 */
  moveSheet(sheetId: string, at: number): void;
  /** 与左 / 右邻格交换（右键菜单与键盘的等价操作）。 */
  shiftPane(leafId: string, side: Side): void;
}

/**
 * `projectRoot`：`undefined` = 还不知道（/api/meta 没回来），`null` = 拿不到（不读写 cookie，照常用）。
 */
export function useWorkspace(projectRoot: string | null | undefined): WorkspaceApi {
  const [ws, setWs] = useState<Workspace>(EMPTY_WORKSPACE);
  const latest = useRef(ws);
  latest.current = ws;
  const cookie = projectRoot === undefined || projectRoot === null ? null : nameFor(projectRoot);
  const ready = projectRoot !== undefined;

  // 第一次知道项目根：从 cookie 恢复。`restored` 和恢复出来的工作区在同一次更新里生效。
  const restoring = useRef(false);
  const [restored, setRestored] = useState(false);
  useEffect(() => {
    if (!ready || restoring.current) return;
    restoring.current = true;
    const saved = cookie === null ? EMPTY_WORKSPACE : deserialize(readCookie(document.cookie, cookie));
    if (saved.sheets.length > 0) setWs(saved);
    setRestored(true);
  }, [ready, cookie]);

  // 写 cookie：拖分隔条的过程中不写，松手时写。
  const dragging = useRef(false);
  useEffect(() => {
    if (cookie === null || !restored || dragging.current) return;
    document.cookie = `${cookie}=${serialize(ws)}; Path=/; SameSite=Strict; Max-Age=31536000`;
  }, [ws, cookie, restored]);

  const committed = useRef<Workspace>(EMPTY_WORKSPACE);
  useEffect(() => {
    const before = committed.current;
    committed.current = ws;
    for (const gone of removedContents(before, ws)) paneDispose(gone);
  }, [ws]);

  const openIntent = useCallback((intent: OpenIntent) => setWs((prev) => open(prev, intent)), []);
  const focus = useCallback((leafId: string) => setWs((prev) => focusPane(prev, leafId)), []);
  const closeSheetById = useCallback((sheetId: string) => setWs((prev) => closeSheet(prev, sheetId)), []);
  const renameSheetById = useCallback((sheetId: string, title: string | null) => setWs((prev) => renameSheet(prev, sheetId, title)), []);
  const setPinnedById = useCallback((sheetId: string, pinned: boolean) => setWs((prev) => setPinned(prev, sheetId, pinned)), []);
  const commitPreviewById = useCallback((sheetId: string) => setWs((prev) => commitPreview(prev, sheetId)), []);
  const activateSheet = useCallback((sheetId: string) => setWs((prev) => activate(prev, sheetId)), []);
  const cycleSheet = useCallback((step: 1 | -1) => setWs((prev) => cycle(prev, step)), []);
  const closeLeaf = useCallback((leafId: string) => setWs((prev) => close(prev, leafId)), []);
  const closeTerms = useCallback((addresses: readonly string[]) => setWs((prev) => closeTerminals(prev, addresses)), []);
  const setRatio = useCallback((sheetId: string, path: SplitPath, ratio: number, min: number, done: boolean) => {
    dragging.current = !done;
    setWs((prev) => {
      const next = setSplitRatio(prev, sheetId, path, ratio, min);
      // 松手时比例没变（点了一下没拖）也要写一次 cookie：拖动中跳过的那几次。
      return done && next === prev ? { ...prev } : next;
    });
  }, []);
  const movePaneTo = useCallback((leafId: string, toSheetId: string, intoLeafId: string, side: Side) => {
    setWs((prev) => movePane(prev, leafId, toSheetId, intoLeafId, side));
  }, []);
  const movePaneTab = useCallback((leafId: string, sheetId: string) => {
    setWs((prev) => movePaneToSheet(prev, leafId, sheetId));
  }, []);
  const moveSheetTo = useCallback((sheetId: string, at: number) => {
    setWs((prev) => moveSheet(prev, sheetId, at));
  }, []);
  const shiftPaneBy = useCallback((leafId: string, side: Side) => {
    setWs((prev) => shiftPane(prev, leafId, side));
  }, []);
  const rebindLive = useCallback((live: readonly LiveTerminal[]) => {
    const result = rebind(latest.current, live);
    if (result.ws !== latest.current) setWs(result.ws);
    return result.gone;
  }, []);

  return useMemo(
    () => ({
      ws,
      ready,
      restored,
      open: openIntent,
      focus,
      close: closeLeaf,
      closeSheet: closeSheetById,
      renameSheet: renameSheetById,
      setPinned: setPinnedById,
      commitPreview: commitPreviewById,
      activate: activateSheet,
      cycle: cycleSheet,
      closeTerminals: closeTerms,
      setRatio,
      rebind: rebindLive,
      movePane: movePaneTo,
      movePaneToTab: movePaneTab,
      moveSheet: moveSheetTo,
      shiftPane: shiftPaneBy,
    }),
    [
      ws,
      ready,
      restored,
      openIntent,
      focus,
      closeLeaf,
      closeSheetById,
      renameSheetById,
      setPinnedById,
      commitPreviewById,
      activateSheet,
      cycleSheet,
      closeTerms,
      setRatio,
      rebindLive,
    ],
  );
}
