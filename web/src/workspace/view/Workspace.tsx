// 工作区视图（PLAN §4.26）：画当前标签页的分屏树，每个面板的内容经注册表渲染（`renderPane`），
// 这里不 import 具体页面（arch.test.ts 检查）。
//
// 现在只画当前标签页（WK1 的外观）：一个标签页、一个面板，包装元素 `.sheet` / `.pane` 是 `display: contents`，不参与
// 排版，只给验证留句柄（`.sheet[data-sheet]`、`.pane[data-pane][data-content][data-focused]`）。
// 面板按 id 作 key：换内容时 id 不变，终端面板换终端不重新挂载（不闪）。

import type { ReactNode } from "react";
import { type Content, contentKey, type OpenIntent, type Sheet, type Workspace } from "../model/sheets.ts";
import { leaves } from "../model/tree.ts";
import { type PaneEnv, renderPane } from "../registry.ts";

export interface WorkspaceViewProps {
  ws: Workspace;
  /** 一个面板都没有时显示的内容。 */
  empty: ReactNode;
  onOpen(intent: OpenIntent): void;
  onClose(leafId: string): void;
}

export function WorkspaceView({ ws, empty, onOpen, onClose }: WorkspaceViewProps) {
  const sheet = ws.sheets.find((entry) => entry.id === ws.active);
  if (sheet === undefined) return <>{empty}</>;
  return <SheetView sheet={sheet} ws={ws} onOpen={onOpen} onClose={onClose} />;
}

function SheetView({
  sheet,
  ws,
  onOpen,
  onClose,
}: {
  sheet: Sheet;
  ws: Workspace;
  onOpen(intent: OpenIntent): void;
  onClose(leafId: string): void;
}) {
  return (
    <div className="sheet" data-sheet={sheet.id}>
      {leaves(sheet.root).map((leaf) => {
        const env: PaneEnv = {
          paneId: leaf.id,
          focused: ws.active === sheet.id && sheet.focus === leaf.id,
          visible: true,
          open: onOpen,
          closeSelf: () => onClose(leaf.id),
          // 标题栏随 WK2 来。
          setTitle: () => {},
        };
        return (
          <div
            key={leaf.id}
            className="pane"
            data-pane={leaf.id}
            data-content={contentKey(leaf.content)}
            data-focused={env.focused}
          >
            <PaneContent content={leaf.content} env={env} />
          </div>
        );
      })}
    </div>
  );
}

function PaneContent({ content, env }: { content: Content; env: PaneEnv }) {
  return <>{renderPane(content, env)}</>;
}
