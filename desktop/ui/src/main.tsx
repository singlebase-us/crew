// 桌面外壳选择页的入口（PLAN §4.12、§4.14）。
//
// 不放宽 CSP（tauri.conf.json 的 `default-src 'self'`）：没有内联脚本、没有动态 import，
// 产物是单个 app.js + 单个 app.css（vite.config.ts 里固定了文件名）。
//
// 不套 StrictMode：这页没有可复用的子树，App 自己用一个 ref 保证只处理一次外壳状态。
// 按保存的选择自动启动由外壳自己做（不先打开这页，免得它闪一下），这页只在需要用户时出现。

import { createRoot } from "react-dom/client";
import { App } from "./App";
import { chooserLang, makeI18n, trayTable } from "./i18n";
import { getState, setTrayTexts, themeOf } from "./tauri";
import "./app.css";

const root = document.getElementById("root");
// 开发者不变量，用户看不到，不进词典；i18n 的棘轮只认汉字字面量，所以英文不需要放行条目。
if (root === null) throw new Error("index.html is missing #root");

// 语言要用外壳记下的 `ui_lang`，所以先读一次外壳状态，再在首帧之前定语言；
// 这次读到的状态原样交给 App，不再读第二遍。不在外壳里时读不到，按浏览器语言。
const boot = getState();
void boot
  .then(
    (state) => state,
    () => null,
  )
  .then((state) => {
    // 主题跟员工页（外壳记下的 `ui_theme`），在首帧之前定：靠 `prefers-color-scheme` 时，WebView2
    // 报的值在选择页开着时会变，点「启动」那一下闪成浅色（2026-12-03 录屏）。
    const theme = themeOf(state?.ui_theme ?? null);
    if (theme !== null) document.documentElement.dataset["theme"] = theme;
    const i18n = makeI18n(chooserLang(state?.ui_lang ?? null, navigator.languages));
    document.documentElement.lang = i18n.lang;
    // 托盘跟网页语言（proposal §3.3.1）：每次打开选择页都把整张译文表交给外壳。
    // 失败时托盘保持内置英文，不影响启动，只在控制台记一条。
    setTrayTexts(i18n.lang, trayTable()).catch((err: unknown) => {
      console.warn("crew: set_tray_texts failed", err);
    });
    createRoot(root).render(<App i18n={i18n} boot={boot} />);
  });
