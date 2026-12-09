// 有效键表的 React context（PLAN §4.39.6）：`App.tsx` 算出键表、套在最外层，帮助弹层与按钮提示从这里取键位，
// 不再各自写死 `Ctrl+…`（macOS 上是 Cmd）。

import { createContext, useContext, type ReactNode } from "react";
import { ariaOf, labelsOf, type Keymap } from "./resolve.ts";

const KeymapContext = createContext<Keymap | null>(null);

export function KeymapProvider({ keymap, children }: { keymap: Keymap; children: ReactNode }) {
  return <KeymapContext.Provider value={keymap}>{children}</KeymapContext.Provider>;
}

export function useKeymap(): Keymap {
  const keymap = useContext(KeymapContext);
  // 漏套 Provider 是程序错误：悄悄退回默认键表会让以后的自定义键在这里显示错。
  if (keymap === null) throw new Error("useKeymap: no KeymapProvider above this component");
  return keymap;
}

export interface KeyLabel {
  /** 给 `<Hint keys>` 的显示（第一个键）；解绑时 undefined（不显示 `<kbd>`）。 */
  keys: string | undefined;
  /** 给 `aria-keyshortcuts`；解绑或只有两步键时 undefined（不写这个属性）。 */
  aria: string | undefined;
}

/** 一条命令的键位显示与 ARIA 写法。 */
export function useKeyLabel(id: string): KeyLabel {
  const keymap = useKeymap();
  return { keys: labelsOf(keymap, id)[0], aria: ariaOf(keymap, id) ?? undefined };
}
