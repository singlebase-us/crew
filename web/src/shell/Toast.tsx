// toast：右下角一条提示（`#toast` / `#toast-msg`，verify-crew 依赖这两个 id）。
// 成功提示 2.6 秒后自动消失（`ms` 可以改，退出码提示是 5 秒，§4.26 交互模型 v2 X1）；错误提示常驻，带关闭按钮。

import { createContext, useContext, useEffect } from "react";
import { useT } from "../i18n/I18nProvider";
import { Hint } from "../widgets/Tooltip.tsx";

export interface ToastMessage {
  text: string;
  error?: boolean;
  /** 非错误提示停留多久（毫秒）；不给时 2.6 秒。 */
  ms?: number;
}

type Notify = (message: ToastMessage) => void;

const ToastContext = createContext<Notify>(() => {});

export { ToastContext };

/** 在组件里拿到 `notify({ text })` / `notify({ text, error: true })`。 */
export function useToast(): Notify {
  return useContext(ToastContext);
}

export function ToastHost({ message, onClose }: { message: ToastMessage | null; onClose: () => void }) {
  const t = useT();
  useEffect(() => {
    if (!message || message.error) return;
    const id = window.setTimeout(onClose, message.ms ?? 2600);
    return () => window.clearTimeout(id);
  }, [message, onClose]);

  const error = message?.error === true;
  return (
    <div
      id="toast"
      className={error ? "toast err" : "toast"}
      role={error ? "alert" : "status"}
      aria-live={error ? "assertive" : "polite"}
      hidden={message === null}
    >
      <span id="toast-msg">{message?.text ?? ""}</span>
      <Hint label={t("Dismiss notification")}>
        <button
          id="toast-close"
          className="toast-close"
          type="button"
          aria-label={t("Dismiss notification")}
          hidden={!error}
          onClick={onClose}
        >
          ×
        </button>
      </Hint>
    </div>
  );
}
