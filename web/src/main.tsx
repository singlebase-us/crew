// 入口：把 <App /> 挂到 index.html 的 #root。
//
// 这里没有内联脚本，也没有动态 import：CSP 是 `default-src 'self'`，产物必须是单个 app.js
// （PLAN §2 的前端构建规则）。

import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { App } from "./App";
import { I18nProvider, applyLang } from "./i18n/I18nProvider";
import { detect } from "./i18n/core";
import { ErrorBoundary } from "./shell/ErrorBoundary";
import "./app.css";

// 语言在首帧之前定下来：index.html 里不写死 lang（proposal §3.3），标题也在这里先设好，
// 免得桌面外壳读到一次错语言的标题。
const lang = detect({ cookie: document.cookie, languages: navigator.languages });
applyLang(lang);

const root = document.getElementById("root");
// 开发者不变量，用户看不到，不进词典；i18n 的棘轮只认汉字字面量，所以英文不需要放行条目。
if (root === null) throw new Error("index.html is missing #root");

createRoot(root).render(
  <StrictMode>
    <I18nProvider initialLang={lang}>
      <ErrorBoundary>
        <App />
      </ErrorBoundary>
    </I18nProvider>
  </StrictMode>,
);
