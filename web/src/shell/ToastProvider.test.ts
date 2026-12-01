// toast 的持有者在 `App` 外面（WK4 评审 I1）。
//
// 原来的写法是 `App` 自己 `useState` + `<ToastContext.Provider>`，但 `App` 自己也在调 `useEndTerminal`
// （关 shell 格、关标签页、标题栏右键「退出」），而组件读不到自己返回值里才提供的 context：`useToast()`
// 拿到默认的空函数，结束失败的提示被吞掉。假 hc 里关一个不存在的地址能看到 404，但 `.toast` 一直藏着。
//
// 仓库没有 DOM 测试环境（PLAN §2 不为测试引入 jsdom），所以这里断言源码结构：持有者必须在 `main.tsx`
// 里包住 `App`，`App` 只能 `useToast()` 读、不许自己 `Provider` / `createContext`。把 `App` 改回自带
// `Provider` 这条就失败——那时 `App` 里的 `useToast()` 会静默退化成空函数，没有别的检查能发现。

import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { test } from "node:test";

const read = (path: string) => readFileSync(new URL(path, import.meta.url), "utf8");

const main = read("../main.tsx");
const app = read("../App.tsx");
const provider = read("../shell/ToastProvider.tsx");

test("toast 的持有者包住 App，App 自己只读不提供", () => {
  // 入口：<ToastProvider> 在外面、<App /> 在它里面。
  const at = main.indexOf("<ToastProvider>");
  assert.ok(at >= 0, "main.tsx 里没有 <ToastProvider>：App 会读到默认的空 notify");
  const close = main.indexOf("</ToastProvider>", at);
  const appAt = main.indexOf("<App />", at);
  assert.ok(close > 0 && appAt > at && appAt < close, "<App /> 必须在 <ToastProvider> 里面");

  // App 不许自己提供 toast：自带 Provider 时 useToast() 读到的是默认值（就是 I1 的根因）。
  assert.equal(app.includes("ToastContext.Provider"), false, "App 不该自己提供 ToastContext");
  assert.equal(app.includes("createContext"), false, "App 不该自己造 toast 的状态");
  assert.match(app, /const notify = useToast\(\);/u, "App 应该用 useToast() 拿到同一个 notify");

  // 持有者本身：状态 + notify + ToastHost 在同一个组件里，`App` 不必再渲染一遍 ToastHost。
  assert.match(provider, /useState<ToastMessage \| null>/u);
  assert.match(provider, /<ToastHost message=\{toast\} onClose=\{close\} \/>/u);
  assert.equal(app.includes("<ToastHost"), false, "ToastHost 跟着持有者走，App 里不该再有一个");
});
