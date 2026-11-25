// toast：右下角一条提示（`#toast` / `#toast-msg`，verify-crew 依赖这两个 id）。
// 成功提示 2.6 秒后自动消失；错误提示常驻，带关闭按钮。

import { createContext, useContext, useEffect } from "react";
import { useT } from "../i18n/I18nProvider";

export interface ToastMessage {
  text: string;
  error?: boolean;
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
    const id = window.setTimeout(onClose, 2600);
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
      <button
        id="toast-close"
        className="toast-close"
        type="button"
        aria-label={t("shell.toast_close_label")}
        title={t("shell.toast_close_label")}
        hidden={!error}
        onClick={onClose}
      >
        ×
      </button>
    </div>
  );
}
