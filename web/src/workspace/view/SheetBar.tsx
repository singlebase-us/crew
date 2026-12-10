// 顶栏里的标签栏（PLAN §4.26「主区上方一行顶栏」）：标签并进顶栏这一行，行宽只是主区的宽度。
//
// 名字由调用方给（`label`）：员工页是 title 加员工名、终端是给人看的名字、协作图和设置是界面文案。
// 视图层不认员工和终端，所以这里只按内容键顺序画标签页，不查名字；「有没有未保存的修改」同样由
// 调用方（`dirty`）回答。
//
// 视觉（视觉稿 2026-12-01，用户拍板）：标签贴顶栏下沿（2026-12-09 起 32px）；左端是种类字形（不靠颜色区分种类，
// 种类不是状态）：员工实例终端用 `Bot`，网页新开的 shell 与其它终端用 `SquareTerminal`；右端一个槽位——
// 常规是 ×，有未保存修改时是强调色圆点，悬停 / 选中让位给 ×；
// 选中的标签「内嵌」进下面的内容（用户 2026-12-09，照 Obsidian）：同一个底色、底部反向圆角，样式全在
// `app.css` 的 `.sheet-tab`，位置动画在 `tabMotion.ts`。标签宽按名字在 `--tab-min`–`--tab-max`（120–240px）之间、
// 不压缩，名字占满标签内可用宽度；总宽超出标签条就横向滚动，「+」在滚动区之外。
//
// 键盘用户不需要额外的 tab 语义：每个标签页是两个普通的 `<button>`（选中、关闭），Tab 键能走到，
// `Ctrl+Tab` 由 `App` 的命令处理。
//
// WK5：标签可以拖着换位置（`SHEET_TYPE`），也可以接住从面板拖过来的那一格（`PANE_TYPE`，落进来就搬进这一页）。
// 等价操作是标签上的右键菜单（左移 / 右移）和 `Alt+←/→`，三个入口都走同一个 `onMove` / `onDropPane`。
//
// 右键菜单还有关闭三项（用户 2026-12-02）：关闭 / 关闭其他 / 关闭全部；关标签页本身只是不看内容，
// 结束 shell 的规则在 `App`（§4.26 交互模型 v2 C1–C3）。
//
// 重命名（用户 2026-12-02，照 herdr 的标签重命名）：双击名字或右键「重命名」进入行内输入，回车确认、
// Esc 取消、清空回到自动名字；输入框失焦也算确认。句柄：`input[data-rename]`。
//
// 固定（用户 2026-12-02，照 VS Code 的固定标签 `pinnedTabSizing: normal`）：右键「固定 / 取消固定」，
// 固定页排在最左一组、宽度不变，右端槽位换成图钉（点它 = 取消固定），× 不出现；固定页只能和固定页换位置，
// 非固定页拖不到它们前面。`data-pinned="1"`，图钉是 `.sheet-tab-pin`。

import { type DragEvent, type KeyboardEvent, useCallback, useEffect, useRef, useState } from "react";
import { Bot, FileDiff, Network, Plus, Settings, SquareTerminal, Users, X, type LucideIcon } from "lucide-react";
import { useT } from "../../i18n/I18nProvider";
import { ContextMenu, type MenuRequest } from "../../widgets/ContextMenu";
import { useKeyLabel } from "../../keymap/KeymapProvider.tsx";
import { Hint } from "../../widgets/Tooltip.tsx";
import { StatusGlyph } from "../../widgets/statusGlyph.tsx";
import { carries, decodeDrag, dropIndex, PANE_TYPE, SHEET_TYPE } from "../model/drag.ts";
import { canCloseSheet, canMoveSheet, canTakePane, isPageSheet, TAB_TITLE_MAX } from "../model/sheets.ts";
import { type Content, sheetContent, type Workspace } from "../model/sheets.ts";
import { activatesSheet, type TabClickPart } from "../model/tabClick.ts";
import { PinGlyph } from "./PinGlyph";
import { sheetName } from "./sheetName.ts";
import { prefersReducedMotion, useTabMotion, whenStripSettles } from "./tabMotion.ts";
import { useTabStripWheel } from "../../keys/useTabStripWheel.ts";

/** 左端种类图标：终端 / 员工页 / 协作图 / 设置 / 改动。五种形状，不靠颜色。 */
const KIND_ICON: Record<Content["kind"], LucideIcon> = { term: SquareTerminal, staff: Users, flow: Network, settings: Settings, changes: FileDiff };

/**
 * 一个标签页左端的种类图标（大小固定 12px，和原来的字号对齐）。员工实例的终端与网页新开的 shell 都是
 * `term`，靠 `agent` 分开：前者 `Bot`，后者 `SquareTerminal`。实例数据还没到时 `agent` 为否，先画通用字形。
 *
 * 刚启动、hc 还没报状态的实例（「启动中」，用户 2026-12-09）这一格换成状态字形「…」：和左栏、
 * 面板标题栏同一个 `StatusGlyph`，提示写 Starting；hc 报了状态就回到种类图标。
 */
function KindGlyph({ kind, agent, starting }: { kind: Content["kind"]; agent: boolean; starting: boolean }) {
  const t = useT();
  if (starting) {
    const label = t("Starting");
    return (
      <Hint label={label}>
        <span className="st s" role="img" aria-label={label}>
          <StatusGlyph name="starting" />
        </span>
      </Hint>
    );
  }
  const Icon = agent && kind === "term" ? Bot : KIND_ICON[kind];
  return <Icon size={12} aria-hidden="true" />;
}

/** 点击落在标签的哪个部位：先认两个按钮里的元素（圆点 / × / 图钉），再认字形与名字，其余算空白。 */
function tabClickPart(target: Element | null): TabClickPart {
  if (target === null) return "chrome";
  if (target.closest(".sheet-tab-close") !== null) return "close";
  if (target.closest(".sheet-tab-pin") !== null) return "pin";
  if (target.closest(".sheet-tab-glyph") !== null) return "glyph";
  if (target.closest(".sheet-tab-name") !== null) return "name";
  return "chrome";
}

export interface SheetBarProps {
  ws: Workspace;
  /** 标签页上显示的名字（按它的聚焦内容取）。 */
  label: (content: Content) => string;
  /** 这个标签页里有没有未保存的修改（右端槽位显示圆点）。 */
  dirty: (content: Content) => boolean;
  /** 这个内容是不是员工实例的终端（含 Commander、网页 shell 里前台跑员工的）。 */
  agentTerminal: (content: Content) => boolean;
  /** 这个内容是不是刚启动、hc 还没报状态的实例（标签页左端换成「…」，用户 2026-12-09）。 */
  startingTerminal: (content: Content) => boolean;
  onActivate: (sheetId: string) => void;
  onClose: (sheetId: string) => void;
  /** 右键菜单的「关闭其他」：除了这一页，其余全关。 */
  onCloseOthers: (sheetId: string) => void;
  /** 右键菜单的「关闭全部」。 */
  onCloseAll: () => void;
  /** 重命名：`""` 是回到自动名字（`Sheet.title = null`）。 */
  onRename: (sheetId: string, title: string) => void;
  /** 固定 / 取消固定（用户 2026-12-02）。 */
  onPin: (sheetId: string, pinned: boolean) => void;
  /** 预览标签转常驻（双击标签、或用户动过这一页；用户 2026-12-02）。 */
  onCommit: (sheetId: string) => void;
  /** 新建标签页（WK4 起是新 shell）。 */
  onNew: () => void;
  /** 把标签页挪到第 `at` 位（拖拽、右键菜单、`Alt+←/→` 共用，WK5）。 */
  onMove: (sheetId: string, at: number) => void;
  /** 一格面板被拖到这一页的标签上：搬进这一页（WK5）。 */
  onDropPane: (leafId: string, sheetId: string) => void;
  /** 标签位置动画开不开：实例与员工数据到之前是否（名字会从地址换成正式叫法，那次换宽不该让整排标签滑）。 */
  motion: boolean;
}

export function SheetBar({
  ws,
  label,
  dirty,
  agentTerminal,
  startingTerminal,
  onActivate,
  onClose,
  onCloseOthers,
  onCloseAll,
  onRename,
  onPin,
  onCommit,
  onNew,
  onMove,
  onDropPane,
  motion,
}: SheetBarProps) {
  const t = useT();
  const newTabKey = useKeyLabel("new_shell_tab");
  const strip = useRef<HTMLDivElement | null>(null);
  const [overflow, setOverflow] = useState(false);
  const [shifted, setShifted] = useState(false);
  const [drag, setDrag] = useState<string | null>(null);
  const [over, setOver] = useState<string | null>(null);
  const [menu, setMenu] = useState<MenuRequest | null>(null);
  // 正在重命名哪一页，以及输入框里的草稿（用户 2026-12-02）。
  const [renaming, setRenaming] = useState<{ sheetId: string; text: string } | null>(null);
  const closeMenu = useCallback(() => setMenu(null), []);

  // 右键菜单：关闭三项（用户 2026-12-02）在前，固定 / 取消固定，重命名，左移 / 右移就是 `Alt+←/→` 的同一件事，
  // 到头了置灰。固定页不能关（先取消固定），左移右移也不能跨过固定组与非固定组的分界（`canMoveSheet`）。
  const openMenu = (sheetId: string, name: string, index: number, at: { x: number; y: number }) => {
    const sheet = ws.sheets.find((entry) => entry.id === sheetId);
    const pinned = sheet?.pinned === true;
    setMenu({
      x: at.x,
      y: at.y,
      label: t("Actions for {name}", { name }),
      items: [
        { id: "close-tab", label: t("Close"), disabled: !canCloseSheet(ws, sheetId), onSelect: () => onClose(sheetId) },
        {
          id: "close-other-tabs",
          label: t("Close others"),
          disabled: ws.sheets.filter((entry) => !entry.pinned).length <= 1 && !pinned,
          onSelect: () => onCloseOthers(sheetId),
        },
        { id: "close-all-tabs", label: t("Close all"), disabled: ws.sheets.every((entry) => entry.pinned), onSelect: () => onCloseAll() },
        pinned
          ? { id: "unpin-tab", label: t("Unpin"), onSelect: () => onPin(sheetId, false) }
          : { id: "pin-tab", label: t("Pin"), onSelect: () => onPin(sheetId, true) },
        { id: "rename-tab", label: t("Rename"), onSelect: () => startRename(sheetId) },
        {
          id: "move-tab-left",
          label: t("Move tab left"),
          disabled: !canMoveSheet(ws, sheetId, index - 1),
          onSelect: () => onMove(sheetId, index - 1),
        },
        {
          id: "move-tab-right",
          label: t("Move tab right"),
          disabled: !canMoveSheet(ws, sheetId, index + 1),
          onSelect: () => onMove(sheetId, index + 1),
        },
      ],
    });
  };

  /** 进入重命名：草稿是现有的自定义名（没有就空着，让自动名字当占位符）。 */
  const startRename = (sheetId: string) => {
    const sheet = ws.sheets.find((entry) => entry.id === sheetId);
    if (sheet === undefined) return;
    setRenaming({ sheetId, text: sheet.title ?? "" });
  };

  /** 结束重命名：`commit` 才写回（Esc 取消、点别处算确认）。 */
  const finishRename = (commit: boolean) => {
    const current = renaming;
    setRenaming(null);
    if (current === null || !commit) return;
    onRename(current.sheetId, current.text);
  };
  const onTabKeyDown = (event: KeyboardEvent<HTMLButtonElement>, sheetId: string, index: number) => {
    if (!event.altKey) return;
    if (event.key === "ArrowLeft") {
      event.preventDefault();
      onMove(sheetId, index - 1);
    } else if (event.key === "ArrowRight") {
      event.preventDefault();
      onMove(sheetId, index + 1);
    }
  };
  // 拖动中的 `dragover` 只读得到类型：标签页认标签页，标签也认面板（落进来就搬进这一页）。
  // 面板能不能落进这一页由模型的 `canTakePane` 回答（整页标签页、已满 8 格的不接）：这里只是不
  // 调 `preventDefault`，浏览器就画「不可放下」；真正的拒绝在 `movePane` 那一侧。
  const onTabDragOver = (event: DragEvent<HTMLDivElement>, fromSheet: string, sheetId: string) => {
    const types = Array.from(event.dataTransfer.types);
    const tab = carries(types, SHEET_TYPE);
    const pane = carries(types, PANE_TYPE);
    if (!tab && !pane) return;
    // 拖一格进来时，这一页接不接由模型说；拖的是标签页时照旧只调顺序。
    if (pane && !tab && !canTakePane(ws, sheetId)) return;
    // 标签页拖不过固定组的分界（用户 2026-12-02）：不接就画「不可放下」，模型那边也拒绝。
    if (tab && !pane && fromSheet !== "" && !canMoveSheet(ws, fromSheet, ws.sheets.findIndex((sheet) => sheet.id === sheetId))) return;
    event.preventDefault();
    event.dataTransfer.dropEffect = "move";
    setOver((prev) => (prev === sheetId ? prev : sheetId));
  };
  const onTabDrop = (event: DragEvent<HTMLDivElement>, sheetId: string, index: number) => {
    const pane = decodeDrag(event.dataTransfer.getData(PANE_TYPE));
    const from = event.dataTransfer.getData(SHEET_TYPE);
    setOver(null);
    setDrag(null);
    if (pane !== null && pane.kind === "pane") {
      event.preventDefault();
      onDropPane(pane.leafId, sheetId);
      return;
    }
    const source = ws.sheets.findIndex((sheet) => sheet.id === from);
    if (source < 0) return;
    event.preventDefault();
    const rect = event.currentTarget.getBoundingClientRect();
    onMove(from, dropIndex(source, index, event.clientX > rect.left + rect.width / 2));
  };

  // 溢出与「左边还藏着标签」：两者都用 mask 渐隐表示（`data-over` / `data-shift`）。
  // 标签条宽度正在补间时不量：半路的宽度比内容窄，会被当成溢出（用户看到两端闪一下渐隐），补间完再量。
  const measureNow = useCallback(() => {
    const el = strip.current;
    if (el === null) return;
    setOverflow(el.scrollWidth > el.clientWidth + 1);
    setShifted(el.scrollLeft > 0);
  }, []);
  const measure = useCallback(() => {
    const el = strip.current;
    if (el !== null) whenStripSettles(el, measureNow);
  }, [measureNow]);

  // 新开、关闭、换位置后标签滑到新位置，不跳（用户 2026-12-09）；名字还没取到正式叫法前只记位置。
  // 只有这些会改标签的位置或宽度：哪几页、什么顺序、名字、固定、预览斜体、哪一页在改名。键不变的提交只记位置，
  // 字体晚到、缩放、界面字体设置这类不经 React 的布局变化不会在下一次随便什么重渲染时被补成一次滑动。
  const motionKey =
    ws.sheets.map((sheet) => `${sheet.id}\u0000${sheetName(sheet, label)}\u0000${sheet.pinned ? 1 : 0}${sheet.preview ? 1 : 0}`).join("\u0001") +
    `\u0002${renaming?.sheetId ?? ""}`;
  useTabMotion(strip, motion, motionKey);

  // 滚轮左右滚（用户 2026-12-02，参照 VS Code）：溢出时竖滚与横滑都滚标签条，Ctrl+滚轮仍是缩放。
  useTabStripWheel(strip, measure);

  useEffect(() => {
    const el = strip.current;
    if (el === null) return;
    measure();
    const observer = new ResizeObserver(measure);
    observer.observe(el);
    return () => observer.disconnect();
  }, [measure, ws.sheets.length]);

  // 当前标签页始终滚进视野：12 个标签在 1280 窗口里必然溢出。按补间结束后的宽度判断（同上），平滑滚过去，
  // 减少动态效果时直接跳到位；滚动中的 `data-shift` 由 `onScroll` 跟着量。
  useEffect(() => {
    const el = strip.current;
    if (el === null) return;
    whenStripSettles(el, () => {
      const tab = el.querySelector<HTMLElement>(`[data-sheet="${ws.active ?? ""}"]`);
      if (!tab) return;
      if (tab.offsetLeft < el.scrollLeft || tab.offsetLeft + tab.offsetWidth > el.scrollLeft + el.clientWidth) {
        el.scrollTo({ left: tab.offsetLeft - 8, behavior: prefersReducedMotion() ? "auto" : "smooth" });
        measure();
      }
    });
  }, [ws.active, measure]);

  const activeSheet = ws.sheets.find((sheet) => sheet.id === ws.active);
  return (
    <>
      <div
        className="sheet-tabs"
        ref={strip}
        // 桌面 app：顶栏是窗口拖动区，标签条要排除（PLAN §4.12「窗口控制」）。
        // 标签要能点、能用 HTML5 拖着重排；窗口拖动会在 mousedown 上
        // preventDefault，那会连 dragstart 一起断掉。
        data-tauri-drag-region="false"
        data-over={overflow ? "1" : "0"}
        data-shift={shifted ? "1" : "0"}
        // 选中标签和下面的内容同一个底色：整页标签页（员工页、设置）下面是页面底色，分屏页下面是聚焦格的标题栏。
        data-page={activeSheet !== undefined && isPageSheet(activeSheet) ? "1" : "0"}
        onScroll={measure}
      >
        {ws.sheets.map((sheet, index) => {
          const content = sheetContent(sheet)?.content ?? null;
          const agent = content !== null && agentTerminal(content);
          const starting = content !== null && startingTerminal(content);
          const name = sheetName(sheet, label);
          const active = sheet.id === ws.active;
          const edited = content !== null && dirty(content);
          const drafting = renaming?.sheetId === sheet.id;
          const pinned = sheet.pinned;
          return (
            <div
              className={active ? "sheet-tab on" : "sheet-tab"}
              data-sheet={sheet.id}
              data-active={active ? "1" : "0"}
              data-dirty={edited ? "1" : "0"}
              data-pinned={pinned ? "1" : "0"}
              data-preview={sheet.preview ? "1" : "0"}
              data-drag={drag === sheet.id ? "1" : "0"}
              data-drop={over === sheet.id ? "1" : "0"}
              key={sheet.id}
              data-rename-open={drafting ? "1" : "0"}
              // 重命名时不能拖：输入框里选字会被拖拽抢走。
              draggable={!drafting}
              onDragStart={(event) => {
                event.dataTransfer.effectAllowed = "move";
                event.dataTransfer.setData(SHEET_TYPE, sheet.id);
                event.dataTransfer.setData("text/plain", name);
                setDrag(sheet.id);
              }}
              onDragEnd={() => {
                setDrag(null);
                setOver(null);
              }}
              onDragOver={(event) => onTabDragOver(event, drag ?? "", sheet.id)}
              onDragLeave={() => setOver((prev) => (prev === sheet.id ? null : prev))}
              onDrop={(event) => onTabDrop(event, sheet.id, index)}
              // 激活绑在整个标签上（用户 2026-12-03）：点字形、名字、空白都算；关闭 / 图钉自己处理。
              onClick={(event) => {
                const part = tabClickPart(event.target instanceof Element ? event.target : null);
                if (activatesSheet(part)) onActivate(sheet.id);
              }}
              onContextMenu={(event) => {
                event.preventDefault();
                openMenu(sheet.id, name, index, { x: event.clientX, y: event.clientY });
              }}
            >
              <span className="sheet-tab-glyph">
                {content === null ? null : (
                  <KindGlyph kind={content.kind} agent={agent} starting={starting} />
                )}
              </span>
              {drafting ? (
                <input
                  className="sheet-tab-name"
                  data-rename={sheet.id}
                  // 草稿为空时显示自动名字当占位符：清空就是回到它。
                  placeholder={sheetName({ ...sheet, title: null }, label)}
                  // 输入时就卡在 40 个 UTF-16 码元，别让人粘贴一大段再悄悄截短（评审 P3）。
                  maxLength={TAB_TITLE_MAX}
                  aria-label={t("Rename {name}", { name })}
                  autoFocus
                  value={renaming.text}
                  onChange={(event) => setRenaming({ sheetId: sheet.id, text: event.target.value })}
                  onKeyDown={(event) => {
                    if (event.key === "Enter") {
                      event.preventDefault();
                      finishRename(true);
                    } else if (event.key === "Escape") {
                      event.preventDefault();
                      finishRename(false);
                    }
                  }}
                  onBlur={() => finishRename(true)}
                  onPointerDown={(event) => event.stopPropagation()}
                  onFocus={(event) => event.currentTarget.select()}
                />
              ) : (
                // 名字被省略号截断时才提示全名（看得见的人分辨同名前缀的标签用；读屏本来就念全名）。
                <Hint label={name} whenClipped>
                  <button
                    className="sheet-tab-name"
                    type="button"
                    aria-keyshortcuts="Alt+ArrowLeft Alt+ArrowRight"
                    aria-current={active ? "page" : undefined}
                    // 单击激活由外层标签的 onClick 统一处理（键盘回车 / 空格也会冒泡到那里）。
                    // 双击：预览标签先转常驻（VS Code 双击标签 = pin；用户 2026-12-02 的规则里双击也算编辑），
                    // 已经是常驻的才进重命名。
                    onDoubleClick={() => (sheet.preview ? onCommit(sheet.id) : startRename(sheet.id))}
                    onKeyDown={(event) => onTabKeyDown(event, sheet.id, index)}
                  >
                    {name}
                  </button>
                </Hint>
              )}
              {pinned ? (
                // 固定页的右端槽位是图钉（用户 2026-12-02，同 VS Code）：点它就是取消固定，不出现 ×。
                <Hint label={t("Unpin {name}", { name })}>
                  <button
                    className="sheet-tab-pin"
                    type="button"
                    aria-label={t("Unpin {name}", { name })}
                    onClick={() => onPin(sheet.id, false)}
                  >
                    <PinGlyph />
                  </button>
                </Hint>
              ) : (
                <Hint label={edited ? t("Close {name} (unsaved changes)", { name }) : t("Close {name}", { name })}>
                  <button
                    className="sheet-tab-close"
                    type="button"
                    aria-label={edited ? t("Close {name} (unsaved changes)", { name }) : t("Close {name}", { name })}
                    onClick={() => onClose(sheet.id)}
                  >
                    <span className="sheet-tab-dot" aria-hidden="true">
                      ●
                    </span>
                    <span className="sheet-tab-x" aria-hidden="true">
                      <X size={10} />
                    </span>
                  </button>
                </Hint>
              )}
            </div>
          );
        })}
      </div>
      {menu === null ? null : <ContextMenu menu={menu} onClose={closeMenu} />}
      <Hint label={t("New tab with a shell")} keys={newTabKey.keys}>
        <button
          id="new-tab"
          className="icon-btn"
          type="button"
          aria-label={t("New tab with a shell")}
          aria-keyshortcuts={newTabKey.aria}
          onClick={onNew}
        >
          <Plus size={14} aria-hidden="true" />
        </button>
      </Hint>
    </>
  );
}
