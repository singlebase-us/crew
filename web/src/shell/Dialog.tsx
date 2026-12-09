// 弹层：原生 <dialog> + showModal()。用原生元素是因为 verify-crew 用 `dialog[open]` 判断
// 弹层是否打开，键盘焦点与 Esc 也由浏览器负责（PLAN §4.6、verify-crew 的稳定句柄表）。

import { useCallback, useEffect, useRef, useState, type ReactNode } from "react";
import { useT } from "../i18n/I18nProvider";

export interface ModalProps {
  title: string;
  onClose: () => void;
  children: ReactNode;
  /** 底部按钮；调用方自己决定哪个是 primary / danger。 */
  actions?: ReactNode;
  wide?: boolean;
  /**
   * 打开时把焦点放到哪（弹层内的选择器）；不给就由 `showModal()` 放在第一个可聚焦元素上。带悬停提示的
   * 按钮不能当初始焦点：聚焦即出提示，提示开着时第一次 Esc 只关提示、不关弹层（PLAN §4.14「悬停提示」）。
   */
  initialFocus?: string;
}

/** 弹层内容。只在 `open` 时挂载，所以 `dialog[open]` 选择器始终成立。 */
export function Modal({ title, onClose, children, actions, wide, initialFocus }: ModalProps) {
  const ref = useRef<HTMLDialogElement>(null);
  // 打开前焦点在哪：`showModal()` 会把焦点挪进弹层，关掉时浏览器只还给「打开它的」那个元素——
  // 可弹层常常是删掉节点关的，这条路不可靠（WK4 评审 P2-5）。自己记下来，关的时候亲手还回去。
  const opener = useRef<HTMLElement | null>(null);

  useEffect(() => {
    const dialog = ref.current;
    const active = document.activeElement;
    if (active instanceof HTMLElement && active !== document.body) opener.current = active;
    // 初始焦点用 `autofocus` 属性交给 `showModal()` 自己放（打开前挂上）：先让它落到第一个元素、再挪走
    // 不行——落上去的那一下已经开了提示，Radix 受控状态在同一批更新里吞掉随后的「关」，提示留着。
    // 只在打开那一刻放一次：之后内容变了（安装进度）不再抢焦点。
    if (dialog && initialFocus !== undefined) dialog.querySelector<HTMLElement>(initialFocus)?.setAttribute("autofocus", "");
    if (dialog && !dialog.open) dialog.showModal();
  }, []);

  // 卸载前先 `close()` 再把焦点还给打开它的那个元素：直接摘掉节点焦点就掉回 `<body>`，键盘用户得从
  // 页面开头重新 Tab（WK4 评审 P2-5）。
  useEffect(() => {
    const dialog = ref.current;
    return () => {
      if (dialog?.open === true) dialog.close();
      const back = opener.current;
      if (back !== null && back !== document.body && back.isConnected) back.focus();
    };
  }, []);

  // Esc：原生 dialog 会触发 cancel，我们把它变成 onClose，让调用方清掉自己的 open 状态。
  useEffect(() => {
    const dialog = ref.current;
    if (!dialog) return;
    const onCancel = (event: Event) => {
      event.preventDefault();
      onClose();
    };
    dialog.addEventListener("cancel", onCancel);
    return () => dialog.removeEventListener("cancel", onCancel);
  }, [onClose]);

  return (
    <dialog ref={ref} className={wide ? "dlg wide" : "dlg"}>
      <h2>{title}</h2>
      <div className="dlg-body">{children}</div>
      <div className="dlg-actions">{actions}</div>
    </dialog>
  );
}

export interface ConfirmRequest {
  title: string;
  message: ReactNode;
  okLabel: string;
  /** 取消按钮的文字；不给就是「取消」。 */
  cancelLabel?: string;
  danger?: boolean;
}

/**
 * 确认框：`const [confirmEl, confirm] = useConfirm()`，`await confirm({…})` 返回布尔。
 * `confirmEl` 要渲染在返回它的组件里（通常和页面同一层）。
 */
export function useConfirm(): [ReactNode, (request: ConfirmRequest) => Promise<boolean>] {
  const t = useT();
  const [pending, setPending] = useState<{ request: ConfirmRequest; resolve: (answer: boolean) => void } | null>(null);

  const confirm = useCallback((request: ConfirmRequest) => {
    return new Promise<boolean>((resolve) => setPending({ request, resolve }));
  }, []);

  const settle = (answer: boolean) => {
    pending?.resolve(answer);
    setPending(null);
  };

  const element = pending ? (
    <Modal
      title={pending.request.title}
      onClose={() => settle(false)}
      actions={
        <>
          <button type="button" className="btn" onClick={() => settle(false)}>
            {pending.request.cancelLabel ?? t("Cancel")}
          </button>
          <button
            type="button"
            className={pending.request.danger ? "btn danger" : "btn primary"}
            onClick={() => settle(true)}
          >
            {pending.request.okLabel}
          </button>
        </>
      }
    >
      <p>{pending.request.message}</p>
    </Modal>
  ) : null;

  return [element, confirm];
}
