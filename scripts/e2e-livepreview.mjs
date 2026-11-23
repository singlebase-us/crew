// 实时预览编辑器的浏览器端验收（PLAN §4.9）。不进 cargo test：需要 node + playwright-core + Chromium。
//
// 用法：
//   cargo build --bin crew --examples
//   PLAYWRIGHT_CORE=/path/to/node_modules/playwright-core \
//   CHROME=/path/to/chrome-headless-shell \
//   node scripts/e2e-livepreview.mjs [截图目录]
//
// 全部数据都在新建的临时目录里（HOME、CREW_HOME、项目仓库），hc 用 target/debug/examples/fake-hc（Rust 假 hc），
// 不碰真实的 ~/.crew，不连用户的 hc。stdout 每条断言一行 PASS / FAIL，有 FAIL 时退出码 1。
import { spawn, execFileSync } from "node:child_process";
import { createRequire } from "node:module";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";

const require = createRequire(import.meta.url);
const { chromium } = require(process.env.PLAYWRIGHT_CORE || "playwright-core");

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const crewBin = process.env.CREW_BIN || path.join(root, "target/debug/crew");
const screens = process.argv[2] ? path.resolve(process.argv[2]) : null;

// ---- 临时数据 ----
const tmp = fs.mkdtempSync(path.join(os.tmpdir(), "crew-e2e-lp-"));
const home = path.join(tmp, "home");
const crewHome = path.join(tmp, "crew");
const repo = path.join(tmp, "repo");
for (const d of [home, crewHome, repo]) fs.mkdirSync(d, { recursive: true });
execFileSync("git", ["init", "-q", repo], { env: { ...process.env, GIT_CONFIG_GLOBAL: "/dev/null", HOME: home } });

function addStaff(name, title, profileMd) {
  const dir = path.join(crewHome, "staff", name);
  fs.mkdirSync(dir, { recursive: true });
  fs.writeFileSync(path.join(dir, "profile.toml"), `name = "${name}"\ntitle = "${title}"\nagent = "pi"\nscope = "global"\n`);
  const md = path.join(dir, "PROFILE.md");
  fs.writeFileSync(md, profileMd);
  return md;
}

// LF 文件：覆盖实时预览的各种语法，外加原始 HTML、制表符、全角字符和末尾换行。
const ALICE = [
  "# 标题一",
  "",
  "正文 **粗体** 和 *斜体*、~~删除~~、`代码`。",
  "",
  "- [ ] 待办一",
  "- [x] 已完成",
  "- 普通项",
  "",
  "见 [[bob]] 和 [链接](https://example.com/a)。",
  "",
  "| 列A | 列B |",
  "|---|:-:|",
  "| 1 | 2 |",
  "",
  "> 引用一行",
  "",
  "```rust",
  "fn main() {}",
  "```",
  "",
  "---",
  "",
  "<script>window.__xss = 1</script>",
  "<img src=x onerror=\"window.__xss = 2\">",
  "\t制表符　全角空格",
  "",
].join("\n");
// CRLF 文件：全文 \r\n，包括末尾。
const BOB = ["# 鲍勃", "", "第一行", "第二行", "- 列表项", "\t缩进　全角", ""].join("\r\n");

const aliceMd = addStaff("alice", "实时预览样例", ALICE);
const bobMd = addStaff("bob", "CRLF 样例", BOB);

// ---- 启动 crew serve ----
const server = spawn(crewBin, ["serve", "--port", "0", "--no-open"], {
  cwd: repo,
  env: {
    PATH: process.env.PATH,
    HOME: home,
    CREW_HOME: crewHome,
    CREW_HC: path.join(root, "target/debug/examples/fake-hc"),
    FAKE_HC_LOG: path.join(tmp, "hc.log"),
    GIT_CONFIG_GLOBAL: "/dev/null",
  },
  stdio: ["ignore", "pipe", "pipe"],
});
let serverErr = "";
server.stderr.on("data", (b) => { serverErr += b; });
const url = await new Promise((resolve, reject) => {
  let out = "";
  server.stdout.on("data", (b) => {
    out += b;
    const nl = out.indexOf("\n");
    if (nl >= 0) resolve(out.slice(0, nl).trim());
  });
  server.on("exit", (code) => reject(new Error(`crew serve 提前退出（${code}）：${serverErr}`)));
  setTimeout(() => reject(new Error(`crew serve 10 秒内没有输出地址：${serverErr}`)), 10000);
});

// ---- 断言 ----
let failed = 0;
function check(name, ok, detail = "") {
  if (!ok) failed++;
  console.log(`${ok ? "PASS" : "FAIL"} ${name}${!ok && detail ? `\n     ${detail}` : ""}`);
}
const visible = (s) => JSON.stringify(s);

const browser = await chromium.launch(process.env.CHROME ? { executablePath: process.env.CHROME } : {});
const context = await browser.newContext({ viewport: { width: 1400, height: 820 }, colorScheme: "dark" });
const page = await context.newPage();
const consoleErrors = [];
page.on("console", (m) => { if (m.type() === "error" || /Content Security Policy/i.test(m.text())) consoleErrors.push(m.text()); });
page.on("pageerror", (e) => consoleErrors.push(`pageerror: ${e.message}`));
await page.addInitScript(() => {
  window.__csp = [];
  document.addEventListener("securitypolicyviolation", (e) => window.__csp.push(`${e.violatedDirective} ${e.blockedURI} ${e.sourceFile}:${e.lineNumber}:${e.columnNumber} ${e.sample}`));
});

const shot = async (name) => { if (screens) await page.screenshot({ path: path.join(screens, name) }); };
const editorText = () => page.evaluate(() => activeView.state.sliceDoc());
const lineTexts = () => page.$$eval(".cm-content .cm-line", (ls) => ls.map((l) => l.textContent));
const lineWith = async (needle) => (await lineTexts()).find((t) => t.includes(needle));
// 把光标放到文档里第一次出现 needle 的位置之后 offset 个字符处（等价于用户点击那里）。
// 位置要在 doc.toString() 里找：CM 的位置把换行算 1 个字符，sliceDoc() 在 CRLF 文档里是 2 个。
const placeCursor = (needle, offset = 0) => page.evaluate(([n, o]) => {
  const pos = activeView.state.doc.toString().indexOf(n);
  if (pos < 0) throw new Error(`找不到 ${n}`);
  activeView.dispatch({ selection: { anchor: pos + o } });
  activeView.focus();
}, [needle, offset]);
const cursorToEnd = () => page.evaluate(() => {
  activeView.dispatch({ selection: { anchor: activeView.state.doc.length } });
  activeView.focus();
});
async function openStaff(name) {
  await page.evaluate((n) => { location.hash = `#staff/${n}`; }, name);
  await page.waitForFunction((n) => state.detail && state.detail.name === n && state.detail.docs, name);
}
// 档案 / 交接只有实时预览一种视图，打开 tab 就是编辑器。
const waitEditor = () => page.waitForSelector(".cm-host .cm-content");
// 编辑整块（.doc-pane）在主区域（.body）的内容框里左右留白之差。
const centerGap = () => page.evaluate(() => {
  const body = document.querySelector("main .body.doc-body");
  const pane = document.querySelector(".doc-pane");
  if (!body || !pane) return null;
  const cs = getComputedStyle(body);
  const b = body.getBoundingClientRect();
  const r = pane.getBoundingClientRect();
  const left = r.left - (b.left + parseFloat(cs.paddingLeft));
  const right = (b.right - parseFloat(cs.paddingRight)) - r.right;
  return { left, right, width: r.width };
});
const waitNotDirty = () => page.waitForFunction(() => !state.detail.docs.profile.buf || state.detail.docs.profile.buf === state.detail.docs.profile.text);

try {
  await page.goto(url);
  await openStaff("alice");
  await page.click('.tabs button:has-text("档案")').catch(() => {});

  // 只有实时预览：打开档案就是编辑器，没有视图切换按钮。
  await waitEditor();
  check("打开档案直接是实时预览编辑器", (await page.$(".doc-pane .cm-host .cm-editor")) !== null);
  check("打开时编辑器不抢焦点，光标虽在开头，第一行 # 仍隐藏",
    !(await page.evaluate(() => activeView.hasFocus)) && (await lineWith("标题一")) === "标题一", visible(await lineWith("标题一")));
  check("页面上没有视图切换按钮（阅读 / 实时预览 / 源码）",
    (await page.$$(".seg, [data-mode]")).length === 0 &&
      (await page.$$eval("main button", (bs) => bs.filter((b) => /^(阅读|实时预览|源码)$/.test(b.textContent.trim())).length)) === 0);
  check("没有未保存改动时保存按钮置灰", await page.isDisabled("#save-btn"));
  const wideGap = await centerGap();
  check("宽窗口：编辑器容器水平居中（左右留白差 ≤ 2px）", wideGap && wideGap.left > 2 && Math.abs(wideGap.left - wideGap.right) <= 2, JSON.stringify(wideGap));
  check("宽窗口：编辑整块宽度在 760–820px", wideGap && wideGap.width >= 760 && wideGap.width <= 820, JSON.stringify(wideGap));
  const before5 = (await page.evaluate(() => localStorage.getItem("crew-editor-mode")));
  await page.keyboard.press("Control+e");
  await page.waitForTimeout(100);
  check("Ctrl+E 不再切换视图，也不写 crew-editor-mode", (await page.$(".doc-pane .cm-host .cm-editor")) !== null && before5 === null &&
    (await page.evaluate(() => localStorage.getItem("crew-editor-mode"))) === null);
  await page.setViewportSize({ width: 820, height: 820 });
  const narrowGap = await centerGap();
  check("窄窗口：编辑整块占满主区域（左右留白都是 0）", narrowGap && Math.abs(narrowGap.left) <= 1 && Math.abs(narrowGap.right) <= 1, JSON.stringify(narrowGap));
  await page.setViewportSize({ width: 1400, height: 820 });

  // 字节保真：编辑器里的文本与磁盘逐字节相同。
  check("LF：编辑器文本与磁盘逐字节相同", (await editorText()) === fs.readFileSync(aliceMd, "utf8"));

  // 光标离开：# 和 ** 不可见。
  await cursorToEnd();
  let heading = await lineWith("标题一");
  let para = await lineWith("粗体");
  check("光标不在标题行时 # 隐藏", heading === "标题一", visible(heading));
  check("光标不在粗体里时 ** 隐藏", para && !para.includes("**") && !para.includes("~~") && !para.includes("`"), visible(para));
  check("任务列表渲染成复选框", (await page.$$(".cm-content input.cm-task")).length === 2);
  check("无序列表符号显示成 •", (await lineWith("普通项")) === "• 普通项", visible(await lineWith("普通项")));
  check("光标不在表格里时显示表格部件", (await page.$$eval(".cm-table th", (t) => t.map((x) => x.textContent))).join("|") === "列A|列B");
  check("[[bob]] 渲染成 wikilink 部件", (await page.textContent(".cm-content a.cm-wikilink")) === "bob");
  check("链接只显示文字", (await lineWith("链接")) === "见 bob 和 链接。", visible(await lineWith("链接")));
  await shot("1-live-dark.png");

  // 原始 HTML 按文本显示，不执行。
  const scriptLine = await lineWith("<script>");
  check("<script> 按文本显示", scriptLine === "<script>window.__xss = 1</script>", visible(scriptLine));
  check("<img onerror> 按文本显示", (await lineWith("<img")) === "<img src=x onerror=\"window.__xss = 2\">");
  check("编辑区里没有 script / img 元素，onerror 没执行",
    (await page.$$(".cm-content script, .cm-content img:not(.cm-widgetBuffer)")).length === 0 && (await page.evaluate(() => window.__xss)) === undefined);

  // 光标移回来：标记重新出现。
  await page.click(".cm-content .md-strong");
  para = await lineWith("粗体");
  check("点进粗体后 ** 显示", para.includes("**粗体**"), visible(para));
  await placeCursor("标题一", 1);
  heading = await lineWith("标题一");
  check("光标回到标题行后 # 显示", heading === "# 标题一", visible(heading));
  await shot("2-cursor-in-heading.png");
  await placeCursor("粗体", 1);
  await shot("3-cursor-in-bold.png");
  await placeCursor("列A", 0);
  check("光标进入表格后显示表格源码", (await page.$(".cm-table")) === null && (await lineWith("| 列A | 列B |")) !== undefined);
  await cursorToEnd();

  // 打开 → 不改 → 保存：不发请求，磁盘不变。
  const before = fs.readFileSync(aliceMd);
  const mtime = fs.statSync(aliceMd).mtimeMs;
  await page.keyboard.press("Control+s");
  await page.waitForTimeout(300);
  check("LF：打开 → 不改 → 保存，字节不变", fs.readFileSync(aliceMd).equals(before) && fs.statSync(aliceMd).mtimeMs === mtime);

  // 复选框：点击直接改源码，撤销能还原。
  await page.click(".cm-content input.cm-task >> nth=0");
  check("点复选框后源码 [ ] → [x]", (await editorText()).includes("- [x] 待办一\n"));
  check("点复选框后出现未保存圆点", await page.isVisible('.doc-bar [data-dirty="profile"]'));
  await shot("4-task-checkbox.png");
  await page.keyboard.press("Control+z");
  check("Ctrl+Z 撤销复选框", (await editorText()) === ALICE);
  await waitNotDirty();

  // 改一处 → 保存：磁盘上只有那一处变化。
  await placeCursor("普通项", 3);
  await page.keyboard.type("改");
  await page.keyboard.press("Control+s");
  await page.waitForFunction(() => state.detail.docs.profile.text.includes("普通项改"));
  check("LF：改一处 → 保存，只有那一处变", fs.readFileSync(aliceMd, "utf8") === ALICE.replace("普通项", "普通项改"));

  // 409：读取之后磁盘被别处改了。
  const external = ALICE.replace("标题一", "标题一（CLI 改过）");
  fs.writeFileSync(aliceMd, external);
  await placeCursor("引用一行", 4);
  await page.keyboard.type("！");
  await page.keyboard.press("Control+s");
  await page.waitForSelector("dialog.dlg[open]");
  check("409：弹出「文件已被别处修改」", (await page.textContent("dialog.dlg[open] h2")) === "文件已被别处修改");
  check("409：磁盘上仍是别处写入的内容", fs.readFileSync(aliceMd, "utf8") === external);
  await shot("6-conflict-dialog.png");
  await page.click('dialog.dlg[open] button:has-text("查看差异")');
  await page.waitForSelector("dialog.dlg[open] .diff");
  await shot("7-conflict-diff.png");
  await page.click('dialog.dlg[open] button:has-text("用我的版本覆盖")');
  const mine = ALICE.replace("普通项", "普通项改").replace("引用一行", "引用一行！");
  await page.waitForFunction((m) => state.detail.docs.profile.text === m, mine);
  check("409：用我的版本覆盖后磁盘是我的版本", fs.readFileSync(aliceMd, "utf8") === mine);

  // wikilink 跳到该员工。
  await cursorToEnd();
  await page.click(".cm-content a.cm-wikilink");
  await page.waitForFunction(() => state.detail && state.detail.name === "bob");
  check("点 wikilink 切到 bob", (await page.textContent("#staff .row.sel .name")) === "bob" && (await page.evaluate(() => location.hash)) === "#staff/bob");

  // CRLF 文件。
  await waitEditor();
  check("CRLF：编辑器文本与磁盘逐字节相同", (await editorText()) === BOB);
  const bobBefore = fs.readFileSync(bobMd);
  const bobMtime = fs.statSync(bobMd).mtimeMs;
  await page.keyboard.press("Control+s");
  await page.waitForTimeout(300);
  check("CRLF：打开 → 不改 → 保存，字节不变", fs.readFileSync(bobMd).equals(bobBefore) && fs.statSync(bobMd).mtimeMs === bobMtime);
  await placeCursor("列表项", 3);
  await page.keyboard.press("Enter");
  check("CRLF：列表回车续行用 \\r\\n", (await editorText()).includes("- 列表项\r\n- \r\n"), visible(await editorText()));
  await page.keyboard.press("Control+z");
  check("CRLF：撤销后回到原文", (await editorText()) === BOB);
  await placeCursor("第二行", 3);
  await page.keyboard.type("改");
  await page.keyboard.press("Control+s");
  await page.waitForFunction(() => state.detail.docs.profile.text.includes("第二行改"));
  check("CRLF：改一处 → 保存，只有那一处变", fs.readFileSync(bobMd, "utf8") === BOB.replace("第二行", "第二行改"));

  // 交接不存在：直接是空编辑器（带占位提示），输入后保存即新建。
  await page.click('.tabs button:has-text("交接")');
  await waitEditor();
  check("交接不存在时显示空编辑器和新建提示",
    (await editorText()) === "" && /保存后新建/.test(await page.textContent(".cm-host .cm-placeholder")));
  await page.evaluate(() => activeView.focus());
  await page.keyboard.type("- 下一步：补测试");
  await page.keyboard.press("Control+s");
  await page.waitForFunction(() => state.detail.docs.handoff.exists);
  check("在同一个编辑器里新建交接", (await page.evaluate(() => state.detail.docs.handoff.text)).includes("- 下一步：补测试") &&
    (await page.$(".doc-pane .cm-host .cm-editor")) !== null);
  await page.click('.tabs button:has-text("档案")');
  await waitEditor();

  // 亮色主题截图。
  await openStaff("alice");
  await waitEditor();
  await cursorToEnd();
  await page.click("#theme");
  await page.waitForFunction(() => document.documentElement.dataset.theme === "light");
  await shot("8-live-light.png");

  const csp = await page.evaluate(() => window.__csp);
  check("没有 CSP 违规", csp.length === 0 && !consoleErrors.some((e) => /Content Security Policy/i.test(e)), csp.join("; "));
  // 冲突那一步故意让 PUT 返回 409，Chromium 会把它记成一条资源加载错误；只放过这一条。
  const unexpected = consoleErrors.filter((e) => !/status of 409 \(Conflict\)/.test(e));
  check("409 那一步在控制台留下的只有一条网络错误", consoleErrors.length - unexpected.length === 1);
  check("控制台没有 JS 异常", unexpected.length === 0, unexpected.join("\n     "));
} catch (e) {
  failed++;
  console.log(`FAIL 脚本异常：${e.stack || e}`);
  if (screens) await page.screenshot({ path: path.join(screens, "error.png") }).catch(() => {});
} finally {
  await browser.close();
  server.kill();
  fs.rmSync(tmp, { recursive: true, force: true });
}
console.log(failed ? `${failed} 项失败` : "全部通过");
process.exit(failed ? 1 : 0);
