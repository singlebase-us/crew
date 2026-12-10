// 快捷键帮助（顶栏 `?`）。行从命令表与有效键表生成（`helpRows.ts`，PLAN §4.39.6），macOS 上显示 Cmd。

import { Fragment } from "react";
import { Modal } from "../shell/Dialog";
import { useT, type TFn } from "../i18n/I18nProvider";
import { useKeymap } from "../keymap/KeymapProvider";
import { helpRows } from "./helpRows";

// 复制粘贴的键位由调用方传进来（`../term/clipboardKeys.ts` 的 `helpKeys`；用户 2026-12-04）。
// 这里不 import 那个模块：shell 引 term 会和 term 引 shell/theme.ts 成环（arch.test 也认 `import type`）。

export function HelpDialog({
  onClose,
  onCustomize,
  copyKey,
  pasteKey,
}: {
  onClose: () => void;
  /** 「Customize…」：去设置页的快捷键一节（`#settings/keys`，PLAN §4.39.6）。 */
  onCustomize: () => void;
  copyKey: string;
  pasteKey: string;
}) {
  const t: TFn = useT();
  const rows = helpRows(useKeymap(), { copy: copyKey, paste: pasteKey });
  return (
    <Modal
      title={t("Keyboard shortcuts")}
      onClose={onClose}
      actions={
        <>
          <button type="button" className="btn" id="help-customize" onClick={onCustomize}>
            {t("Customize…")}
          </button>
          <button type="button" className="btn primary" onClick={onClose}>
            {t("Close")}
          </button>
        </>
      }
    >
      <table>
        <tbody>
          {rows.map((row) => (
            <tr key={row.id}>
              <td className="mono tags">
                {row.keys.map((keys, i) => (
                  <Fragment key={keys}>
                    {i > 0 ? " / " : null}
                    {keys.split(" ").map((part, j) => (
                      <kbd key={j}>{part}</kbd>
                    ))}
                  </Fragment>
                ))}
              </td>
              <td>{t(row.label, row.n === undefined ? undefined : { n: row.n })}</td>
            </tr>
          ))}
        </tbody>
      </table>
      <p className="muted">{t("The lint badge in the bottom-left corner appears only when there are lint problems; click it to list them all. A staff member's problems also show at the top of their detail page.")}</p>
    </Modal>
  );
}
