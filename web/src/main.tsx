// 入口：把 <App /> 挂到 index.html 的 #root。
//
// 这里没有内联脚本，也没有动态 import：CSP 是 `default-src 'self'`，产物必须是单个 app.js
// （PLAN §2 的前端构建规则）。

import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { App } from "./App";
import { ErrorBoundary } from "./shell/ErrorBoundary";
import "./app.css";

const root = document.getElementById("root");
if (root === null) throw new Error("index.html 里缺少 #root");

createRoot(root).render(
  <StrictMode>
    <ErrorBoundary>
      <App />
    </ErrorBoundary>
  </StrictMode>,
);
