// 桌面外壳选择页的入口（PLAN §4.12、§4.14）。
//
// 不放宽 CSP（tauri.conf.json 的 `default-src 'self'`）：没有内联脚本、没有动态 import，
// 产物是单个 app.js + 单个 app.css（vite.config.ts 里固定了文件名）。
//
// 不套 StrictMode：挂载后会按保存的选择自动启动一次 `crew serve`，这页也没有可复用的子树；
// App 自己用一个 ref 保证只读一次外壳状态、只自动启动一次。

import { createRoot } from "react-dom/client";
import { App } from "./App";
import "./app.css";

const root = document.getElementById("root");
if (root === null) throw new Error("index.html 里缺少 #root");

createRoot(root).render(<App />);
