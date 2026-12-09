// 安装 / 更新 herdr-core（hc）的对话框（界面 demo，用户 2026-12-09）。状态与按钮的判断在 `hcInstall.ts`，
// 这里只画：说明、装到哪里、将要执行的命令（原样、可复制）、安装中的实时输出、失败时的日志末尾。
//
// `HcInstallHost` 挂在 App 里，有安装器（现在只有 mock，`hcInstaller.ts`）且它说要开时才出现。

import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { ArrowRight, Check, CircleAlert, CircleCheck, Copy, LoaderCircle } from "lucide-react";
import { useT } from "../i18n/I18nProvider";
import { Modal } from "./Dialog";
import { Hint } from "../widgets/Tooltip.tsx";
import {
  ACTION_LABEL,
  hcDialogView,
  installCommand,
  logTail,
  manualWhere,
  targetName,
  type HcAction,
  type HcInstallState,
} from "./hcInstall";
import { hcInstaller, useHcSnapshot } from "./hcInstaller";

export function HcInstallHost() {
  const installer = hcInstaller();
  const snapshot = useHcSnapshot(installer);
  if (installer === null || snapshot?.dialog == null) return null;
  return <HcInstallDialog state={snapshot.dialog} onStart={installer.start} onDismiss={installer.dismiss} />;
}

export interface HcInstallDialogProps {
  state: HcInstallState;
  /** 「下载并安装」「更新」「重试」。 */
  onStart: () => void;
  /** 「稍后」「关闭」「完成」，以及 Esc（可关闭时）。 */
  onDismiss: () => void;
}

type Copied = "ok" | "failed" | null;

/** 写剪贴板；没有剪贴板（非安全上下文）或被拒时返回 `false`，由界面说「请手动选中复制」。 */
async function writeClipboard(text: string): Promise<boolean> {
  const clipboard: Clipboard | undefined = navigator.clipboard;
  if (clipboard === undefined) return false;
  try {
    await clipboard.writeText(text);
    return true;
  } catch {
    return false;
  }
}

export function HcInstallDialog({ state, onStart, onDismiss }: HcInstallDialogProps) {
  const t = useT();
  const view = hcDialogView(state);
  const command = installCommand(state.target);
  const where = targetName(state.target);
  const whereText = t(where.msg, where.params);
  const [copied, setCopied] = useState<Copied>(null);

  // 「已复制」两秒后变回「复制」。
  useEffect(() => {
    if (copied === null) return;
    const timer = setTimeout(() => setCopied(null), 2000);
    return () => clearTimeout(timer);
  }, [copied]);

  const copy = () => {
    void writeClipboard(command).then((ok) => setCopied(ok ? "ok" : "failed"));
  };

  const run = (action: HcAction) => {
    if (action === "install" || action === "update" || action === "retry") onStart();
    else onDismiss();
  };

  const icon =
    state.step === "done" ? (
      <CircleCheck size={18} className="hc-mark ok" aria-hidden="true" />
    ) : state.step === "failed" ? (
      <CircleAlert size={18} className="hc-mark bad" aria-hidden="true" />
    ) : null;

  return (
    <Modal
      title={t(view.title.msg, view.title.params)}
      // 安装中 Esc 不关：脚本跑到一半关掉，用户就不知道装没装好。
      onClose={view.closable ? onDismiss : () => {}}
      // 初始焦点给主操作：第一个可聚焦元素是带提示的「复制命令」，聚焦就冒提示、还要按两次 Esc。
      initialFocus=".dlg-actions .btn.primary"
      actions={
        <>
          {view.copyAction ? (
            <button type="button" className="btn hc-copy-manual" id="hc-copy-manual" onClick={copy}>
              {copied === "ok" ? t("Copied") : t("Copy command (manual install)")}
            </button>
          ) : null}
          {view.actions.map((action) => (
            <button
              key={action.id}
              type="button"
              className={action.primary ? "btn primary" : "btn"}
              id={`hc-${action.id}`}
              onClick={() => run(action.id)}
            >
              {t(ACTION_LABEL[action.id])}
            </button>
          ))}
        </>
      }
    >
      <div className="hc-install" id="hc-dialog" data-step={state.step}>
        <p className="hc-lead">
          {icon}
          <span>{t(view.lead.msg, { target: whereText, ...view.lead.params })}</span>
        </p>
        {/* 装到哪里：只在确认前单列；之后的状态在说明里已经说了。 */}
        {view.command !== "copyable" ? null : (
          <dl className="hc-facts">
            {state.step === "update" ? (
              <>
                <dt>{t("Version")}</dt>
                <dd className="hc-versions">
                  <span className="mono">{state.current}</span>
                  <ArrowRight size={13} className="hc-arrow" aria-label={t("to")} />
                  <span className="mono hc-new">{state.latest}</span>
                </dd>
              </>
            ) : null}
            <dt>{t("Installs to")}</dt>
            <dd id="hc-target">{whereText}</dd>
          </dl>
        )}
        {view.command === "none" ? null : (
          <div className="hc-cmd-block">
            <div className="hc-label">
              {view.command === "running" ? t("Running") : t("Command to run:")}
            </div>
            <div className="hc-cmd">
              {view.command === "running" ? <LoaderCircle size={14} className="hc-spin" aria-hidden="true" /> : null}
              <code className="mono" id="hc-command">
                {command}
              </code>
              {/* 提示固定写「复制命令」：Radix 点击即关提示、指针不离开不会再开，成功的「已复制」放在下面的状态行里说。 */}
              {view.command === "copyable" ? (
                <Hint label={t("Copy command")}>
                  <button
                    type="button"
                    className="icon-btn hc-copy"
                    id="hc-copy"
                    onClick={copy}
                    aria-label={t("Copy command")}
                  >
                    {copied === "ok" ? <Check size={14} aria-hidden="true" /> : <Copy size={14} aria-hidden="true" />}
                  </button>
                </Hint>
              ) : null}
            </div>
            {view.command === "copyable" ? (
              <p className="faint hc-manual">{t(manualWhere(state.target).msg, manualWhere(state.target).params)}</p>
            ) : null}
          </div>
        )}
        {copied === "ok" ? (
          <p className="faint hc-copied" role="status">
            {t("Copied")}
          </p>
        ) : null}
        {copied === "failed" ? (
          <p className="hc-copy-failed" role="status">
            {t("Could not reach the clipboard; select the command and copy it yourself.")}
          </p>
        ) : null}
        {state.step === "installing" ? <LiveLog log={state.log} /> : null}
        {state.step === "failed" ? <FailedLog log={state.log} command={command} /> : null}
      </div>
    </Modal>
  );
}

/** 安装中的实时输出：贴着底部滚；用户往上翻了就不再拽回去，翻回底部再接着跟。 */
function LiveLog({ log }: { log: readonly string[] }) {
  const t = useT();
  const ref = useRef<HTMLPreElement>(null);
  const pinned = useRef(true);
  useLayoutEffect(() => {
    const el = ref.current;
    if (el !== null && pinned.current) el.scrollTop = el.scrollHeight;
  }, [log.length]);
  return (
    <pre
      ref={ref}
      className="hc-log"
      id="hc-log"
      aria-live="polite"
      aria-label={t("Install script output")}
      tabIndex={0}
      onScroll={(event) => {
        const el = event.currentTarget;
        pinned.current = el.scrollHeight - el.scrollTop - el.clientHeight < 4;
      }}
    >
      {log.length === 0 ? <span className="faint">{t("Waiting for output…")}</span> : log.join("\n")}
    </pre>
  );
}

/** 失败时的日志：默认只给末尾几行（错误通常在那），可展开全部。 */
function FailedLog({ log, command }: { log: readonly string[]; command: string }) {
  const t = useT();
  const [all, setAll] = useState(false);
  const tail = logTail(log);
  const shown = all ? log : tail;
  return (
    <div className="hc-fail">
      <div className="hc-label">
        {all ? t("Full output") : t("Last lines of output")}
        {tail.length < log.length ? (
          <button type="button" className="link" id="hc-log-toggle" aria-expanded={all} onClick={() => setAll(!all)}>
            {all ? t("Show last lines only") : t(["Show full log ({n} line)", "Show full log ({n} lines)"], { n: log.length })}
          </button>
        ) : null}
      </div>
      <pre className={all ? "hc-log full" : "hc-log"} id="hc-log" tabIndex={0} aria-label={t("Install script output")}>
        {shown.join("\n")}
      </pre>
      <div className="hc-label">{t("Command")}</div>
      <div className="hc-cmd">
        <code className="mono">{command}</code>
      </div>
    </div>
  );
}
