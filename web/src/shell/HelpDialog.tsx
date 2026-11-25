// 快捷键帮助（顶栏 `?`）。内容与 app.js 的 SHORTCUTS 一致。

import { Modal } from "../shell/Dialog";
import { useT, type TFn } from "../i18n/I18nProvider";
import type { Key } from "../i18n/messages";

/** 键位固定，说明走词典：`[键位, key]`。 */
const SHORTCUTS: [string, Key][] = [
  ["/", "shell.shortcut_focus_search"],
  ["j k", "shell.shortcut_move_staff"],
  ["?", "shell.shortcut_show_help"],
  ["Ctrl+S", "shell.shortcut_save"],
  ["Esc", "shell.shortcut_close"],
];

export function HelpDialog({ onClose }: { onClose: () => void }) {
  const t: TFn = useT();
  return (
    <Modal
      title={t("shell.help_title")}
      onClose={onClose}
      actions={
        <button type="button" className="btn primary" onClick={onClose}>
          {t("common.close_btn")}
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
      <p className="muted">{t("shell.help_lint_note")}</p>
    </Modal>
  );
}
