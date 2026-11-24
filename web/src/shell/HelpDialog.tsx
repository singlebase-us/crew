// 快捷键帮助（顶栏 `?`）。内容与 app.js 的 SHORTCUTS 一致。

import { Modal } from "../shell/Dialog";

const SHORTCUTS: [string, string][] = [
  ["/", "聚焦搜索框"],
  ["j k", "在员工之间上下移动"],
  ["?", "显示这个帮助"],
  ["Ctrl+S", "保存正在编辑的档案 / 交接"],
  ["Esc", "关闭弹层 / 离开搜索框"],
];

export function HelpDialog({ onClose }: { onClose: () => void }) {
  return (
    <Modal
      title="快捷键"
      onClose={onClose}
      actions={
        <button type="button" className="btn primary" onClick={onClose}>
          关闭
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
              <td>{what}</td>
            </tr>
          ))}
        </tbody>
      </table>
      <p className="muted">
        顶栏的 ▲ lint N 只在有 lint 问题时出现，点开列出全部问题；员工的问题同时显示在他的详情页顶部。
      </p>
    </Modal>
  );
}
