// 桌面外壳选择页的入口（PLAN §4.12、§4.14）。
//
// 页面本身还是第 0 阶段搬过来的旧实现（`app.js`，无框架），第 1 阶段由 fe-dev-3 用 React 重写；
// 这里只负责让它走同一条 Vite 构建流水线：样式从 app.css 进来，逻辑从 app.js 进来。
// `window.__TAURI__.core.invoke` 由 tauri.conf.json 的 withGlobalTauri 提供。

import "./app.css";
import "./app.js";
