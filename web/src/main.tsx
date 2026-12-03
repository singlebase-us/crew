// 入口：把 <App /> 挂到 app.html 的 #root。
//
// 这里没有内联脚本，也没有动态 import：CSP 是 `default-src 'self'`，产物必须是单个 app.js
// （PLAN §2 的前端构建规则）。

import { StrictMode, useEffect } from "react";
import { createRoot } from "react-dom/client";
import { App } from "./App";
import { getBackend, loadDesktop, onBackendRestarted, pageReady, setUiLang } from "./api/desktop";
import { inShell } from "./api/ipc";
import { openIpcLink } from "./term/session/ipcLink";
import { setOpenLink } from "./term/session/link";
import { termSessions } from "./term/session/TermSessions";
import { applyStoredTheme } from "./shell/theme";
import { migrateTermFont } from "./term/useTermSettings";
import { canRender, loadFonts } from "./widgets/fontCatalog";
import { applyStoredUiPrefs } from "./widgets/uiPrefs";
import { I18nProvider, applyLang } from "./i18n/I18nProvider";
import { detect, LANG_COOKIE } from "./i18n/core";
import { migrateLegacy, readPref } from "./i18n/prefs";
import { Boot } from "./shell/Boot";
import { ErrorBoundary } from "./shell/ErrorBoundary";
import { ToastProvider } from "./shell/ToastProvider";
import "./app.css";

/** 第一屏提交之后告诉外壳可以显示窗口了；放在错误边界外，`App` 抛错时错误页同样算第一屏。 */
function Ready() {
  useEffect(pageReady, []);
  return null;
}

/** 失败后重试连上了：旧的终端流都已结束，各会话现在就重连（同 `backend-restarted`）。 */
function recovered(): void {
  termSessions.backendRestarted();
}

async function start(): Promise<void> {
  // 存下的主题在第一个 await 之前套上：外壳在页面 load 完成时才显示窗口（desktop/src/reveal.rs），
  // 那一刻背景必须已经是对的颜色。
  applyStoredTheme();
  // 在 app 里：`/api/*` 与终端流都经外壳（PLAN §4.31）；外壳的数据（运行位置、窗口边框）先读好。
  if (inShell()) {
    setOpenLink(openIpcLink);
    onBackendRestarted(() => termSessions.backendRestarted());
  }
  // serve 可能还没连上（外壳先开窗口，PLAN §4.12「启动」）：首帧按这时的状态画骨架或真界面。
  const [shell, backend] = await Promise.all([loadDesktop(), getBackend()]);

  // 旧版存在 cookie 里的偏好搬进 localStorage（只做一次，见 `i18n/prefs.ts`）：app 里由外壳转来
  // 旧来源的 cookie，页面自己的 `document.cookie` 在新来源下是空的。
  migrateLegacy(shell === null ? document.cookie : shell.legacyCookie);
  // 语言在首帧之前定下来：index.html 里不写死 lang（proposal §3.3），标题也在这里先设好。
  const lang = detect({ stored: readPref(LANG_COOKIE), languages: navigator.languages });
  applyLang(lang);
  setUiLang(lang);

  // 界面字体与缩放也在首帧之前套上（设置页「界面」）；终端字体的旧串在读到字体表之后迁移成一个族名。
  await applyStoredUiPrefs();
  void loadFonts().then((fonts) => migrateTermFont(fonts.map((font) => font.name), canRender));

  const root = document.getElementById("root");
  // 开发者不变量，用户看不到，不进词典；i18n 的棘轮只认汉字字面量，所以英文不需要放行条目。
  if (root === null) throw new Error("app.html is missing #root");

  createRoot(root).render(
    <StrictMode>
      <I18nProvider initialLang={lang} onChange={setUiLang}>
        {/* toast 的持有者在 `App` 外面：`App` 自己也要弹「结束失败」（WK4 评审 I1），组件读不到自己
            返回值里才提供的 context。 */}
        <ToastProvider>
          <ErrorBoundary>
            <Boot initial={backend} onRecovered={recovered}>
              <App />
            </Boot>
          </ErrorBoundary>
          <Ready />
        </ToastProvider>
      </I18nProvider>
    </StrictMode>,
  );
}

void start();
