// 架构评审 W1、W3 的接法守卫（PLAN §4.26）。仓库没有 DOM 测试环境（PLAN §2 不为测试引入 jsdom），
// 逻辑在 `workspace/model/sheets.test.ts`（`removedContents`、`staffIn`）里测，这里守住源码里「谁调谁」：
// - W1：会话的结束由工作区按模型差异驱动（`useWorkspace` → `paneDispose` → 终端的 `dispose`），
//   `TermPane` 只 mount / unmount，句柄上也没有 `release`；
// - W3：员工页是哪个员工，从内容 `{kind: "staff", name}` 里取，不从 App 按地址栏算好的 props 里取。

import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { test } from "node:test";

const read = (path: string) => readFileSync(new URL(path, import.meta.url), "utf8");

test("the workspace ends what leaves the model: useWorkspace disposes removedContents", () => {
  // 结构性地查（评审 A8）：改个变量名、换种写法不该让它失败，少了这一环才该失败。
  const hook = read("../workspace/view/useWorkspace.ts");
  assert.match(hook, /removedContents\(/u, "useWorkspace must diff the model");
  assert.match(hook, /paneDispose\(/u, "useWorkspace must dispose what left the model");
  assert.match(read("./term.tsx"), /dispose[\s\S]{0,80}\.release\(/u, "the terminal pane's dispose must release its session");
});

test("TermPane only mounts and unmounts; its handle cannot end the session", () => {
  const pane = read("../term/TermPane.tsx");
  assert.doesNotMatch(pane, /\.release\(/u, "TermPane must not end sessions; the workspace does, through dispose");
  const service = read("../term/session/TermSessions.ts");
  const handle = /export interface TermHandle \{([\s\S]*?)\n\}/u.exec(service);
  assert.ok(handle !== null, "TermHandle not found; update this guard");
  assert.doesNotMatch(handle[1] ?? "", /\brelease\(/u, "TermHandle must not offer release()");
});

test("the staff page takes its name from the content, not from the address bar", () => {
  const staff = read("./staff.tsx");
  assert.match(staff, /render[\s\S]{0,60}content\.name/u, "the staff page must be rendered with the content's name");
  // 每个员工页自己按名字取详情（交互模型 v2 O2），App 不再只拉一个。
  assert.match(read("../pages/StaffPage.tsx"), /api\.staff\.get\(name, signal\)/u, "the staff page must load the detail by its own name");
  // App 不再把按路由算好的详情整份塞给员工页。
  assert.doesNotMatch(read("./deps.ts"), /^\s*staff: StaffPageProps;/mu);
});

test("closing a staff page, deleting or renaming a staff member asks only about that member's unsaved changes", () => {
  // V1 评审 U1：每个员工一个员工页后，未保存检查要按员工问（`confirmDiscard(owner)`），不能问全局。
  assert.match(read("./staff.tsx"), /canClose: \(content\) => confirmDiscard\(content\.name\)/u);
  assert.match(read("../pages/DeleteDialog.tsx"), /confirmDiscard\(name\)/u);
  assert.match(read("../pages/RenameDialog.tsx"), /confirmDiscard\(name\)/u);
});
