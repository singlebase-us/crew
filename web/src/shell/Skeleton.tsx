// 主界面的骨架屏（PLAN §4.12「启动」，用户 2026-12-03）：外壳先开窗口、后台连 serve，这一屏就是窗口的首帧。
// 布局与真界面同一套 class（`.app`、`aside`、`.aside-head`、`header`、`main`），左栏的宽度和折叠照存下的来，
// 颜色全走主题变量，所以深浅主题、连上后换成真界面都不跳。连不上时同一屏的内容区换成原因与操作。
//
// 稳定句柄（verify-crew 用）：`#boot`（`data-phase` = `connecting` / `failed`）、`#boot-status`、`#boot-error`、
// `#boot-hint`、`#boot-stderr`、`#boot-retry`、`#boot-switch`。

import { type CSSProperties, useMemo, useState } from "react";
import { PanelLeftClose } from "lucide-react";
import { type BackendState, type RunLocation, desktop, retryStart, switchLocation } from "../api/desktop";
import { mismatchAction, updateErrorText } from "./update";
import { invoke, tauriWindowGlobal } from "../api/ipc";
import { useT } from "../i18n/I18nProvider";
import { useAsideWidth } from "./AsideHandle";
import { storedAsideOpen } from "./collapse";
import { WindowButtons } from "./Topbar";
import { CrewLogo } from "../widgets/CrewLogo.tsx";
import { dragRegion, windowButtons } from "./windowButtons";

/** 左栏里占位的行数：大约一屏在岗 + 员工的样子，不求和真数据一样多。 */
const ROWS = [72, 56, 64, 48, 60, 52];

function Bar({ className = "" }: { className?: string }) {
  return <span className={`skel-bar ${className}`.trim()} aria-hidden="true" />;
}

export function Skeleton({ state }: { state: BackendState }) {
  const t = useT();
  // 和顶栏一样：桌面 app 里左栏顶部与这一行是窗口的拖动区，浏览器里不是。
  const shell = desktop();
  const tauri = tauriWindowGlobal();
  const custom = useMemo(() => windowButtons(shell, tauri) !== null, [shell, tauri]);
  const [width] = useAsideWidth();
  const asideOpen = storedAsideOpen();
  const where = (loc: RunLocation | null) =>
    loc === null ? "" : loc.kind === "wsl" ? t("WSL: {distro}", { distro: loc.distro }) : t("This PC");
  return (
    <div
      id="boot"
      data-phase={state.phase}
      className={asideOpen ? "app" : "app aside-hidden"}
      style={{ "--aside-w": `${width}px` } as CSSProperties}
    >
      <aside hidden={!asideOpen} aria-hidden="true">
        <div className="aside-head" data-tauri-drag-region={dragRegion(shell, tauri)}>
          <span className="icon-btn">
            <PanelLeftClose size={14} aria-hidden="true" />
          </span>
          <b className="brand">
            <CrewLogo />
            crew
          </b>
        </div>
        <div className="aside-body skel-list">
          {ROWS.map((w, i) => (
            <div className="skel-row" key={i}>
              <Bar className="skel-dot" />
              <span className="skel-bar" style={{ "--skel-w": `${w}%` } as CSSProperties} aria-hidden="true" />
            </div>
          ))}
        </div>
        <div className="aside-foot">
          <Bar className="skel-search" />
          <div className="aside-acts">
            <Bar className="skel-icon" />
            <Bar className="skel-icon" />
            <Bar className="skel-icon" />
          </div>
        </div>
      </aside>
      <div className="main-col">
        <header className={custom ? "custom-frame" : undefined} data-tauri-drag-region={dragRegion(shell, tauri)}>
          <div className="skel-tabs" aria-hidden="true">
            <Bar className="skel-tab" />
            <Bar className="skel-tab" />
          </div>
          <WindowButtons />
        </header>
        <main className="boot-main">
          {state.phase === "failed" ? <Failed state={state} where={where(state.location)} /> : <Connecting where={where(state.location)} />}
        </main>
      </div>
    </div>
  );
}

function Connecting({ where }: { where: string }) {
  const t = useT();
  return (
    <div className="boot-panel" role="status" aria-live="polite">
      <p id="boot-status" className="muted">
        {where === "" ? t("Connecting to crew serve…") : t("Connecting to crew serve ({where})…", { where })}
      </p>
    </div>
  );
}

function Failed({ state, where }: { state: Extract<BackendState, { phase: "failed" }>; where: string }) {
  const t = useT();
  // 按下「重试」后外壳立刻改成 connecting 并发事件，这一屏随之换掉；这里只防连点，和记下按钮自己的失败。
  const [busy, setBusy] = useState(false);
  const [actionError, setActionError] = useState<string | null>(null);
  const act = (run: () => Promise<void>) => {
    setBusy(true);
    setActionError(null);
    run().then(
      () => setBusy(false),
      (err: unknown) => {
        setBusy(false);
        setActionError(updateErrorText(err));
      },
    );
  };
  const { problem } = state;
  const action = mismatchAction(problem.apiMismatch, desktop()?.appUpdatable === true);
  return (
    <div className="boot-panel boot-failed" role="alert">
      <h2>{where === "" ? t("Could not connect to crew serve") : t("Could not connect to crew serve ({where})", { where })}</h2>
      {/* 外壳写的原因与下一步是英文（Rust 不写界面中文，DESIGN 第 21 条），照原样显示。 */}
      <p id="boot-error" className="finding err" lang="en">
        {problem.message}
      </p>
      {problem.hint === "" ? null : (
        <p className="finding hint">
          {t("Hint: ")}
          <span id="boot-hint" lang="en">
            {problem.hint}
          </span>
        </p>
      )}
      {problem.stderr.length > 0 ? <pre id="boot-stderr">{problem.stderr.join("\n")}</pre> : null}
      {action === "serve" ? <p><code>crew update</code> <button type="button" className="btn" onClick={() => act(() => navigator.clipboard.writeText("crew update"))}>{t("Copy")}</button></p> : null}
      <div className="boot-actions">
        {action === "app" ? <button type="button" className="btn primary" disabled={busy} onClick={() => act(() => invoke("update_app", { version: problem.apiMismatch?.serveVersion }).then(() => undefined))}>{t("Update crew app")}</button> : null}
        <button id="boot-retry" type="button" className="btn primary" disabled={busy} onClick={() => act(retryStart)}>
          {t("Retry")}
        </button>
        <button id="boot-switch" type="button" className="btn" disabled={busy} onClick={() => act(switchLocation)}>
          {t("Switch WSL environment…")}
        </button>
      </div>
      {actionError === null ? null : (
        <p className="finding err wrap-lines" lang="en">
          {actionError}
        </p>
      )}
    </div>
  );
}
