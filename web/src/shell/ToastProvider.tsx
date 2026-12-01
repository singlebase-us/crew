// toast 的持有者：状态在这里，`App` 和它下面的每个组件都能经 `useToast()` 拿到同一个 `notify`。
//
// 为什么要单独一层（WK4 评审 I1）：`App` 自己也在调 `useEndTerminal`（关 shell 格、关标签页、标题栏
// 右键「退出」），而 `ToastContext.Provider` 原来渲染在 `App` 的返回值里——组件读不到自己返回值里才
// 提供的 context，`useToast()` 拿到的是默认的空函数，结束失败的提示就被吞掉了。持有者提到 `App`
// 外面，任何一层的失败都能弹出来，不用一层层传 `notify`。
//
// `ToastHost` 跟着持有者走：谁有状态谁渲染它，`App` 不必再摆一遍。

import { useCallback, useState, type ReactNode } from "react";
import { ToastContext, ToastHost, type ToastMessage } from "./Toast";

export function ToastProvider({ children }: { children: ReactNode }) {
  const [toast, setToast] = useState<ToastMessage | null>(null);
  const notify = useCallback((message: ToastMessage) => setToast(message), []);
  const close = useCallback(() => setToast(null), []);
  return (
    <ToastContext.Provider value={notify}>
      {children}
      <ToastHost message={toast} onClose={close} />
    </ToastContext.Provider>
  );
}
