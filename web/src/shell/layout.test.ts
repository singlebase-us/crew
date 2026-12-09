// 左栏占满左侧、顶栏只盖主区（用户 2026-11-30）。接下来要把工作区的标签并进顶栏（PLAN §4.26 草案），
// 所以顶栏必须是只负责主区的独立组件：它和左栏的组件互不 import，只通过 App 传进来的
// 「左栏开没开」联系。仓库没有 DOM 测试环境，这里守住源码里的 import。

import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { test } from "node:test";

const read = (path: string) => readFileSync(new URL(path, import.meta.url), "utf8");

function imports(source: string): string[] {
  return [...source.matchAll(/^import[\s\S]*?from\s+"([^"]+)";/gmu)].map((match) => match[1] ?? "");
}

const ASIDE_MODULES = ["./Aside", "./AsideHead", "./AsideHandle", "./StaffList", "./Instances"];

test("Topbar does not import any sidebar component", () => {
  const found = imports(read("./Topbar.tsx")).filter((path) => ASIDE_MODULES.includes(path.replace(/\.tsx?$/u, "")));
  assert.deepEqual(found, []);
});

test("sidebar components do not import the Topbar", () => {
  for (const file of ["./Aside.tsx", "./AsideHead.tsx", "./AsideHandle.tsx"]) {
    const found = imports(read(file)).filter((path) => path.replace(/\.tsx?$/u, "") === "./Topbar");
    assert.deepEqual(found, [], file);
  }
});

test("only one #aside-toggle is rendered at a time", () => {
  // AsideHead 只在左栏展开时挂，顶栏的展开按钮只在收起时出现。
  assert.match(read("../App.tsx"), /\{asideOpen \? <AsideHead /u);
  assert.match(read("./Topbar.tsx"), /\{props\.asideOpen \? null : \(/u);
});

test("a collapsed sidebar leaves the top bar with just the expand button", () => {
  // 用户 2026-12-01：收起后顶栏不再显示 crew 名字，标识只留在左栏顶部（`AsideHead`）。
  const topbar = read("./Topbar.tsx");
  assert.doesNotMatch(topbar, /className="brand"/u);
  assert.match(read("./AsideHead.tsx"), /className="brand"/u);
});

/** `<b className="brand">…</b>` 的内容，空白压成一个空格；没有时返回 null。 */
function brand(source: string): string | null {
  const match = /<b className="brand">([\s\S]*?)<\/b>/u.exec(source);
  return match === null ? null : (match[1] ?? "").replace(/\s+/gu, " ").trim();
}

test("the boot skeleton draws the same brand as the sidebar head, so the name does not jump", () => {
  // 骨架屏是窗口首帧（PLAN §4.12「启动」）；左栏顶部多了 logo 而骨架屏没有时，连上后「crew」右跳 13 px（评审 2026-12-09 P1-2）。
  const head = brand(read("./AsideHead.tsx"));
  assert.equal(head, "<CrewLogo /> crew");
  assert.equal(brand(read("./Skeleton.tsx")), head);
});
