// 工作区视图（PLAN §4.26）：画全部标签页，每个面板的内容经注册表渲染（`renderPane`），这里不 import
// 具体页面（arch.test.ts 检查）。
//
// - 所有标签页都渲染（架构评审 B1）：不是当前标签页的整页 `hidden`，面板的 `env.visible` 为假，终端据此
//   停放；组件卸载只发生在面板真的移动时。
// - 分屏标签页是平铺的：每个面板按模型算出的矩形（`rects`）绝对定位，都是标签页容器的直接子元素、按面板
//   id 作 key。拆分只是多一个兄弟、改几个矩形，原来的面板不会因为换了父节点而重新挂载。
// - 整页标签页（员工页、设置）没有标题栏，包装是 `display: contents`，页面照旧在 `main` 里滚动。
// 标题栏（`PaneTitleBar`）与分隔条（`Divider`）是前端工程师在 `feat/wk2-chrome` 做的展示组件。分隔条
// 按父元素的尺寸换算比例，所以它外面包一层覆盖整个拆分节点的 `.pane-split-box`（不接指针事件）。

import { type CSSProperties, type ReactNode, useCallback, useRef, useState } from "react";
import { useT } from "../../i18n/I18nProvider";
import { ContextMenu, type MenuItem, type MenuRequest } from "../../widgets/ContextMenu";
import { type Content, contentKey, isPageSheet, type OpenIntent, type Sheet, type Workspace } from "../model/sheets.ts";
import { leaves, rects, type SplitPath, splits } from "../model/tree.ts";
import { type PaneAction, type PaneEnv, type PaneTitle, renderPane } from "../registry.ts";
import { Divider } from "./Divider";
import { PaneTitleBar } from "./PaneTitleBar";

/** 面板最小的像素尺寸：大约 20 列 × 5 行再加标题栏（终端自己还有 `clampSize` 兜底）。 */
const MIN_PANE_W_PX = 180;
const MIN_PANE_H_PX = 140;

export interface WorkspaceViewProps {
  ws: Workspace;
  /** 一个面板都没有时显示的内容。 */
  empty: ReactNode;
  open(intent: OpenIntent): void;
  focus(leafId: string): void;
  close(leafId: string): void;
  setRatio(sheetId: string, path: SplitPath, ratio: number, min: number, done: boolean): void;
  /**
   * 标题栏的「向右 / 向下分屏」：WK4 起是「在这个格子里新开一个 shell」（PLAN §4.26），
   * 起点目录由 `App` 从聚焦终端的 cwd 算。视图层只报告「往哪边拆」。
   */
  onSplit(leafId: string, direction: "right" | "down"): void;
}

function defaultTitle(content: Content): PaneTitle {
  return { name: contentKey(content), hint: null, cwd: null, status: null, shell: false, closes: "detach" };
}

const pct = (value: number) => `${(value * 100).toFixed(4)}%`;

export function WorkspaceView(props: WorkspaceViewProps) {
  const t = useT();
  const [titles, setTitles] = useState<Readonly<Record<string, PaneTitle>>>({});
  const [menu, setMenu] = useState<MenuRequest | null>(null);
  // 内容交出来的菜单项：只在打开菜单时读，不参与渲染，所以放 ref。
  const actions = useRef(new Map<string, readonly PaneAction[]>());
  const closeMenu = useCallback(() => setMenu(null), []);
  const setTitle = useCallback((leafId: string, title: PaneTitle) => {
    setTitles((prev) => (JSON.stringify(prev[leafId]) === JSON.stringify(title) ? prev : { ...prev, [leafId]: title }));
  }, []);

  if (props.ws.sheets.length === 0) return <>{props.empty}</>;

  const envFor = (sheet: Sheet, leafId: string): PaneEnv => {
    const visible = props.ws.active === sheet.id;
    return {
      paneId: leafId,
      focused: visible && sheet.focus === leafId,
      visible,
      open: props.open,
      closeSelf: () => props.close(leafId),
      setTitle: (title) => setTitle(leafId, title),
      setActions: (list) => {
        actions.current.set(leafId, list);
      },
    };
  };

  // 标题栏右键：分屏打开协作图、内容自己的项（终端的「退出」）、关闭面板。
  const openMenu = (leafId: string, content: Content, title: PaneTitle, at: { x: number; y: number }) => {
    const beside = (where: "right" | "down") => {
      props.focus(leafId);
      props.open({ content: { kind: "flow" }, where });
    };
    const items: MenuItem[] = [];
    if (content.kind !== "flow") {
      items.push({ id: "flow-right", label: "Open team flow to the right", onSelect: () => beside("right") });
      items.push({ id: "flow-down", label: "Open team flow below", onSelect: () => beside("down") });
    }
    for (const action of actions.current.get(leafId) ?? []) {
      items.push({ id: action.id, label: action.label, danger: action.danger ?? false, onSelect: action.run });
    }
    items.push({ id: "close", label: "Close pane", onSelect: () => props.close(leafId) });
    setMenu({ x: at.x, y: at.y, label: t("Actions for {name}", { name: title.name }), items });
  };

  return (
    <div className="workspace">
      {props.ws.sheets.map((sheet) =>
        isPageSheet(sheet) ? (
          <PageSheet key={sheet.id} sheet={sheet} active={props.ws.active === sheet.id} env={envFor} />
        ) : (
          <SplitSheet
            key={sheet.id}
            sheet={sheet}
            active={props.ws.active === sheet.id}
            env={envFor}
            titles={titles}
            props={props}
            onMenu={openMenu}
          />
        ),
      )}
      {menu === null ? null : <ContextMenu menu={menu} onClose={closeMenu} />}
    </div>
  );
}

function PageSheet({ sheet, active, env }: { sheet: Sheet; active: boolean; env: (sheet: Sheet, leafId: string) => PaneEnv }) {
  const leaf = leaves(sheet.root)[0];
  if (leaf === undefined) return null;
  const paneEnv = env(sheet, leaf.id);
  return (
    <div className="sheet page" data-sheet={sheet.id} hidden={!active}>
      <div className="pane" data-pane={leaf.id} data-content={contentKey(leaf.content)} data-focused={paneEnv.focused}>
        {renderPane(leaf.content, paneEnv)}
      </div>
    </div>
  );
}

function SplitSheet({
  sheet,
  active,
  env,
  titles,
  props,
  onMenu,
}: {
  sheet: Sheet;
  active: boolean;
  env: (sheet: Sheet, leafId: string) => PaneEnv;
  titles: Readonly<Record<string, PaneTitle>>;
  props: WorkspaceViewProps;
  onMenu: (leafId: string, content: Content, title: PaneTitle, at: { x: number; y: number }) => void;
}) {
  const box = useRef<HTMLDivElement>(null);
  const contentOf = new Map(leaves(sheet.root).map((leaf) => [leaf.id, leaf.content]));
  // 比例下限按容器像素算：拆分节点整块有多宽（多高），最小面板就占它的多少。
  const minFor = (dir: "r" | "c", size: number) => {
    const el = box.current;
    if (el === null || size <= 0) return 0;
    const px = (dir === "r" ? el.clientWidth : el.clientHeight) * size;
    return px <= 0 ? 0 : (dir === "r" ? MIN_PANE_W_PX : MIN_PANE_H_PX) / px;
  };
  return (
    <div className="sheet split" data-sheet={sheet.id} hidden={!active} ref={box}>
      {rects(sheet.root).map(({ id, rect }) => {
        const content = contentOf.get(id);
        if (content === undefined) return null;
        const paneEnv = env(sheet, id);
        const title = titles[id] ?? defaultTitle(content);
        return (
          <div
            key={id}
            className="pane split-pane pane-frame"
            data-pane={id}
            data-content={contentKey(content)}
            data-focused={paneEnv.focused}
            style={{ left: pct(rect.x), top: pct(rect.y), width: pct(rect.w), height: pct(rect.h) }}
            onPointerDownCapture={() => props.focus(id)}
          >
            <PaneTitleBar
              paneId={id}
              title={title}
              focused={paneEnv.focused}
              onFocus={() => props.focus(id)}
              onSplit={(direction) => props.onSplit(id, direction)}
              onClose={() => props.close(id)}
              onMenu={(at) => onMenu(id, content, title, at)}
            />
            <div className="pane-body">{renderPane(content, paneEnv)}</div>
          </div>
        );
      })}
      {/* 倒过来画：外层的分隔条盖在里层的上面，两条交会的地方（竖条中点碰到横条一端）拖到的是外层那条。 */}
      {[...splits(sheet.root)].reverse().map((split) => {
        const key = split.path.join("") || "root";
        const along = split.dir === "r" ? split.box.w : split.box.h;
        const style = {
          left: pct(split.box.x),
          top: pct(split.box.y),
          width: pct(split.box.w),
          height: pct(split.box.h),
          "--ratio": String(split.ratio),
        } as CSSProperties;
        return (
          <div key={key} className="pane-split-box" data-dir={split.dir} style={style}>
            <Divider
              direction={split.dir}
              ratio={split.ratio}
              onRatio={(ratio, done) => props.setRatio(sheet.id, split.path, ratio, minFor(split.dir, along), done)}
              onReset={() => props.setRatio(sheet.id, split.path, 0.5, minFor(split.dir, along), true)}
            />
          </div>
        );
      })}
    </div>
  );
}
