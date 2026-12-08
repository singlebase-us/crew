// 快捷键帮助（顶栏 `?`）。内容与 app.js 的 SHORTCUTS 一致。

import { Modal } from "../shell/Dialog";
import { useT, type TFn } from "../i18n/I18nProvider";
import type { Msg } from "../i18n/core";

/** 键位固定，说明随界面语言：`[键位, 英文原句]`。 */
const SHORTCUTS: [string, Msg][] = [
  ["Ctrl+Shift+T", "New tab with a shell"],
  ["Ctrl+Shift+G", "Open the team flow"],
  ["Ctrl+Tab", "Next tab"],
  ["Ctrl+Shift+Tab", "Previous tab"],
  ["Ctrl+Shift+W", "Close the tab (a pinned tab stays; a tab with a staff member keeps its shells)"],
  ["Ctrl+\\", "Split the focused pane to the right"],
  ["Ctrl+K Ctrl+\\", "Split the focused pane downward (the second Ctrl is optional)"],
  ["Ctrl+1…8", "Focus the first … eighth pane"],
  ["Ctrl+K Ctrl+←/→/↑/↓", "Focus the pane to the left, right, above, or below (the second Ctrl is optional)"],
  ["Ctrl+Alt+←/→/↑/↓", "Move the focused pane there (swaps with its neighbour)"],
  ["Alt+← →", "Move a tab left or right"],
  ["Shift+F10", "Menu for a tab or a pane"],
  ["/", "Focus the search box"],
  ["?", "Show this help"],
  ["Ctrl+S", "Save the profile being edited"],
  ["Esc", "Close a dialog / leave the search box"],
];

// 复制粘贴的键位由调用方传进来（`../term/clipboardKeys.ts` 的 `helpKeys`；用户 2026-12-04）。
// 这里不 import 那个模块：shell 引 term 会和 term 引 shell/theme.ts 成环（arch.test 也认 `import type`）。

export function HelpDialog({
  onClose,
  copyKey,
  pasteKey,
}: {
  onClose: () => void;
  copyKey: string;
  pasteKey: string;
}) {
  const t: TFn = useT();
  const rows: [string, Msg][] = [
    [copyKey, "Copy the selection in the terminal"],
    [pasteKey, "Paste into the terminal"],
    ...SHORTCUTS,
  ];
  return (
    <Modal
      title={t("Keyboard shortcuts")}
      onClose={onClose}
      actions={
        <button type="button" className="btn primary" onClick={onClose}>
          {t("Close")}
        </button>
      }
    >
      <table>
        <tbody>
          {rows.map(([keys, what]) => (
            <tr key={keys}>
              <td className="mono tags">
                {keys.split(" ").map((part) =>
                  /^[+/]$/.test(part) ? ` ${part} ` : <kbd key={part}>{part}</kbd>,
                )}
              </td>
              <td>{t(what)}</td>
            </tr>
          ))}
        </tbody>
      </table>
      <p className="muted">{t("The lint badge in the bottom-left corner appears only when there are lint problems; click it to list them all. A staff member's problems also show at the top of their detail page.")}</p>
    </Modal>
  );
}
