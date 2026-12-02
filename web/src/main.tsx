// 入口：把 <App /> 挂到 index.html 的 #root。
//
// 这里没有内联脚本，也没有动态 import：CSP 是 `default-src 'self'`，产物必须是单个 app.js
// （PLAN §2 的前端构建规则）。

import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { App } from "./App";
import { I18nProvider, applyLang } from "./i18n/I18nProvider";
import { detect, LANG_COOKIE } from "./i18n/core";
import { migrateLegacy, readPref } from "./i18n/prefs";
import { ErrorBoundary } from "./shell/ErrorBoundary";
import { ToastProvider } from "./shell/ToastProvider";
import "./app.css";

// 语言在首帧之前定下来：index.html 里不写死 lang（proposal §3.3），标题也在这里先设好，
// 免得桌面外壳读到一次错语言的标题。
// 旧版存在 cookie 里的偏好搬进 localStorage（只做一次，见 `i18n/prefs.ts`）。
migrateLegacy(document.cookie);
const lang = detect({ stored: readPref(LANG_COOKIE), languages: navigator.languages });
applyLang(lang);

const root = document.getElementById("root");
// 开发者不变量，用户看不到，不进词典；i18n 的棘轮只认汉字字面量，所以英文不需要放行条目。
if (root === null) throw new Error("index.html is missing #root");

createRoot(root).render(
  <StrictMode>
    <I18nProvider initialLang={lang}>
      {/* toast 的持有者在 `App` 外面：`App` 自己也要弹「结束失败」（WK4 评审 I1），组件读不到自己
          返回值里才提供的 context。 */}
      <ToastProvider>
        <ErrorBoundary>
          <App />
        </ErrorBoundary>
      </ToastProvider>
    </I18nProvider>
  </StrictMode>,
);
