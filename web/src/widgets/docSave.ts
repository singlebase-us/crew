// 当前打开着文档编辑器的标签，把「保存」注册给全局快捷键。
//
// 为什么要有这一层：旧网页的 Ctrl/⌘+S 是全局的（焦点在员工列表或搜索框里也能保存当前文档），
// 而保存逻辑现在在 DocPane 里（它知道 version、冲突弹层与 toast）。用一个小注册表把两者接起来，
// 不把 React 节点塞进 App 的 props。

import type { Tab } from "../pages/StaffPage";

export type Saver = () => void;

const savers = new Map<Tab, Saver>();

/** 文档标签挂载时登记；返回注销函数（effect 的清理函数直接用）。 */
export function registerDocSaver(tab: Tab, save: Saver): () => void {
  savers.set(tab, save);
  return () => {
    if (savers.get(tab) === save) savers.delete(tab);
  };
}

/** 这个标签是否有打开着的文档（旧的全局 Ctrl+S 只在档案/交接生效）。 */
export function hasDocSaver(tab: Tab): boolean {
  return savers.has(tab);
}

/** 调用该标签的保存；没有文档时返回 false。 */
export function saveDoc(tab: Tab): boolean {
  const save = savers.get(tab);
  if (save === undefined) return false;
  save();
  return true;
}
