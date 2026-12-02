// 当前打开着文档编辑器的标签，把「保存」注册给全局快捷键。
//
// 为什么要有这一层：旧网页的 Ctrl/⌘+S 是全局的（焦点在员工列表或搜索框里也能保存当前文档），
// 而保存逻辑现在在 DocPane 里（它知道 version、冲突弹层与 toast）。用一个小注册表把两者接起来，
// 不把 React 节点塞进 App 的 props。

import type { Tab } from "../pages/StaffPage";

export type Saver = () => void;

// 按「标签 + 员工」登记：员工页每个员工一个、都常驻（交互模型 v2 O2），只按标签登记的话后挂上的会顶掉先挂的，
// Ctrl+S 就可能存了另一个员工的档案。编辑器只在「这一页可见、而且在档案标签上」时登记（见 `DocPane`）。
const savers = new Map<string, Saver>();

const keyOf = (tab: Tab, staff: string) => `${tab}:${staff}`;

/** 文档标签可见时登记；返回注销函数（effect 的清理函数直接用）。 */
export function registerDocSaver(tab: Tab, staff: string, save: Saver): () => void {
  const key = keyOf(tab, staff);
  savers.set(key, save);
  return () => {
    if (savers.get(key) === save) savers.delete(key);
  };
}

/** 调用这个员工这个标签的保存；它没在显示文档时返回 false。 */
export function saveDoc(tab: Tab, staff: string): boolean {
  const save = savers.get(keyOf(tab, staff));
  if (save === undefined) return false;
  save();
  return true;
}
