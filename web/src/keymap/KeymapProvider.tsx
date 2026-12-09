// 有效键表的 React context（PLAN §4.39.6）：`App.tsx` 按 `[keys]` 算出键表、套在最外层，帮助弹层、按钮提示与
// 设置页从这里取键位与 `[keys]` 的问题，不再各自写死 `Ctrl+…`（macOS 上是 Cmd）。

import { createContext, useContext, type ReactNode } from "react";
import { ariaOf, labelsOf, type Keymap, type ResolvedKeymap } from "./resolve.ts";

const KeymapContext = createContext<ResolvedKeymap | null>(null);

export function KeymapProvider({ resolved, children }: { resolved: ResolvedKeymap; children: ReactNode }) {
  return <KeymapContext.Provider value={resolved}>{children}</KeymapContext.Provider>;
}

/** 键表、问题与警告。 */
export function useResolvedKeymap(): ResolvedKeymap {
  const resolved = useContext(KeymapContext);
  // 漏套 Provider 是程序错误：悄悄退回默认键表会让自定义键在这里显示错。
  if (resolved === null) throw new Error("useKeymap: no KeymapProvider above this component");
  return resolved;
}

export function useKeymap(): Keymap {
  return useResolvedKeymap().keymap;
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
