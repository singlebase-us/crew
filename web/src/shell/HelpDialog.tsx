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
  ["Ctrl+Shift+W", "Close the focused pane (a shell pane also ends its shell)"],
  ["Ctrl+\\", "Split the focused pane to the right"],
  ["Ctrl+K Ctrl+\\", "Split the focused pane downward (the second Ctrl is optional)"],
  ["Ctrl+1…8", "Focus the first … eighth pane"],
  ["Ctrl+K Ctrl+←/→/↑/↓", "Focus the pane to the left, right, above, or below (the second Ctrl is optional)"],
  ["Ctrl+Alt+←/→/↑/↓", "Move the focused pane there (swaps with its neighbour)"],
  ["Alt+← →", "Move a tab left or right"],
  ["Shift+F10", "Menu for a tab or a pane"],
  ["/", "Focus the search box"],
  ["j k", "Move the highlight in the staff list"],
  ["Enter", "Open the highlighted staff member"],
  ["?", "Show this help"],
  ["Ctrl+S", "Save the profile being edited"],
  ["Esc", "Close a dialog / leave the search box"],
];

export function HelpDialog({ onClose }: { onClose: () => void }) {
  const t: TFn = useT();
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
          {SHORTCUTS.map(([keys, what]) => (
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
      <p className="muted">{t("The ▲ lint N in the top bar appears only when there are lint problems; click it to list them all. A staff member's problems also show at the top of their detail page.")}</p>
    </Modal>
  );
}
