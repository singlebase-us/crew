// DocPane 的回归守卫：切换界面语言不得重新拉取文档（review-w S1）。
// 症状：`load` 的依赖里有 `t`，切语言 → `useEffect(…, [load])` 重跑 → 用磁盘正文覆盖缓冲区
// 并重建编辑器，未保存的编辑和撤销栈一起丢掉，且不发 save/discard 提示。
// 仓库没有 DOM 测试环境（PLAN §2 不为测试引入 jsdom），所以这里守住源码里的依赖清单：
// 只有 `fetchLatest` / `applyFresh` 能让 `load` 换身份。改了 `load` 的签名就同步改这条断言。

import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { test } from "node:test";

const source = readFileSync(new URL("./DocPane.tsx", import.meta.url), "utf8");

test("DocPane: load 的依赖不跟界面语言走", () => {
  const match = /const load = useCallback\([\s\S]*?\}, \[([^\]]*)\]\);/u.exec(source);
  assert.ok(match !== null, "找不到 `const load = useCallback(…, [ … ]);`，请同步更新这条断言");
  const deps = (match[1] ?? "")
    .split(",")
    .map((item) => item.trim())
    .filter((item) => item !== "");
  assert.deepEqual(deps, ["fetchLatest", "applyFresh"]);
});

test("DocPane: 载入 effect 只依赖 load", () => {
  assert.match(source, /useEffect\(\(\) => \{\s*void load\(\);\s*\}, \[load\]\);/u);
});
