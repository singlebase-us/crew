> PLAN §4.9 在 2026-11-27 瘦身前的原文（基于 `bbd4ddd`），原样保留作历史记录：不再维护，里面的路径、测试名、行号可能已经过时。现行契约见 `docs/PLAN.md` §4.9。

### 4.9 S2 续：实时预览编辑（CodeMirror 6）

（本节原标题是“S3：实时预览编辑”。2026-11-23 起 S3 指“派活、看屏幕、发消息”，已决定不做（§4.0）；本节归入 S2，节号 §4.9 不变，代码注释里的引用仍然有效。）

用户要求「和 Obsidian 那样的 markdown 修改，直接在预览上面改」。PROFILE.md 和交接的编辑区从 `textarea` 换成 CodeMirror 6；记忆仍是单行输入框。依赖与 vendoring 规则见 §2。

**接口**：不新增静态资源。CodeMirror 6 是 npm 依赖，随 `app.js` 一起打进单 chunk（vite 配置见 §4.14）；`web/` 里不再有 `vendor/`。

**CSP**：不加 `'unsafe-inline'` / `'unsafe-eval'`。CM6 的样式由 `style-mod` 写进一个 `<style>` 元素（`adoptedStyleSheets` 只在 shadow root 里用），`default-src 'self'` 会拦掉它，所以首页（只有首页）的 CSP 改成 `default-src 'self'; style-src 'self' 'nonce-<n>'`：`<n>` 是每次响应新生成的 16 字节随机数（十六进制，来源同 token），同时写进 `<meta name="crew-style-nonce">`，`app.js` 经 `EditorView.cspNonce` 交给 CM6。nonce 只放行带它的 `<style>` 元素，不放行行内 `style` 属性；CM6 布局用的行内样式是 CSSOM 赋值，不受 CSP 约束。其余响应仍是 `default-src 'self'`。

pulldown-cmark 把表格对齐写成行内 `style="text-align: …"`，会被 CSP 拦掉（阅读视图表格对齐丢失、控制台报违规）；`crew::markdown::render` 改为输出 `class="al-left|al-center|al-right"`。（网页去掉阅读视图后前端不再显示这段 HTML，但 `/api/render` 和 `render` 保留，接口不变。）

**视图**：只有实时预览（用户要求「就一个，只显示实时预览，然后居中」）。

- 打开档案或交接的 tab 就是实时预览编辑器，可以直接改；没有视图切换按钮，没有阅读视图、源码模式、分栏，`Ctrl/⌘+E` 不再有作用，不用 `localStorage`。
- 居中：文件名、字数、按钮所在的标题行和编辑器作为一整块（`.doc-pane`），在右侧主区域里水平居中，最大宽度 800px；窗口窄时占满主区域，保留主区域原有的 28px 左右内边距。员工标题、tab 栏不动。
- 打开时编辑器不自动获取焦点（`j` / `k` / `/` 仍可用）；点进编辑区开始编辑，`Esc` 让出焦点。保存后重绘时，原来有焦点就还给编辑器。
- 文件不存在（还没有 PROFILE.md、当前项目没有交接）时显示空编辑器和占位提示，输入后保存即新建（`If-Match: absent`）。
- `/api/render` 和 `crew::markdown::render` 保留，接口不变；前端目前不调用。

**实时预览规则**（光标或选区碰到的语法元素显示原始标记，其余隐藏标记、按渲染样式显示）：

- 标题：隐藏 `#` 和后面的空格；字号按级别。
- `**粗**`、`*斜*`、`~~删除~~`、`` `代码` ``：隐藏标记符。
- `[文字](url)`：只显示文字，链接样式；`Ctrl/⌘+点击` 打开，只允许 `http` / `https`，新标签页 + `noopener`。
- `[[员工名]]` / `[[员工名|显示文字]]`：显示成 wikilink 部件，点击跳到 `#staff/<name>`；名字不合法（`^[a-z][a-z0-9_-]{0,15}$`）就按普通文字显示。`[[…]]` 用 `@lezer/markdown` 的行内扩展解析，代码里的 `[[…]]` 不受影响。
- 任务列表 `- [ ]` / `- [x]`：复选框部件，点击直接把源码里的 `[ ]` 改成 `[x]`（或反过来），进撤销栈。
- 无序列表符号显示成 `•`；`---` 显示成分隔线；引用块、围栏代码块按块样式显示，围栏行变淡。
- 表格：光标不在表格里时整块换成表格部件（单元格文字原样，不再解析行内 Markdown）；点击表格或光标进入表格就显示源码。
- 原始 HTML（`<script>`、`<img onerror>` 等）一律按源码文本显示，从不渲染。所有部件都用 DOM API + `textContent` 构造，不用 `innerHTML`。

**字节级保真**：编辑器只是视图，保存的是 `EditorState.doc` 的原文。CM6 默认把 `\r\n` / `\r` 都当换行、读出时统一成 `\n`；前端按原文设置 `EditorState.lineSeparator`：全文的换行都是 `\r\n` 时用 `\r\n`，否则用 `\n`（混用时 `\r` 作为普通字符留在行尾）。这样读出的文本和原文逐字节相同，新插入的行也沿用原文的换行符。制表符、全角字符、末尾换行 CM6 本来就原样保留。没有改动时不发请求。

**保留 S2 的行为**：`Ctrl/⌘+S` 保存、`Ctrl/⌘+B/I`、列表回车续行（`insertNewlineContinueMarkup`）、Backspace 删除列表标记（`deleteMarkupBackward`）、Tab / Shift+Tab 缩进、撤销 / 重做、字数与上限、未保存圆点、切员工 / 离开页面提示、409 冲突（重新载入 / 查看差异 / 覆盖）、「错误 + 提示：」、不自动保存。编辑区里的按键不再触发全局的 `j` / `k` / `/` / `?`。

**验收**：

- `tests/web_bundle.rs`：`index_html_has_no_inline_script`（`web/dist/index.html` 只有带 `src` 的 module 脚本、没有内联 `<script>` 和 `style=` 属性）。
- `tests/serve_api.rs`：`app_js_served_with_js_content_type`（响应体与 `web/dist/app.js` 一致、CSP 仍是 `default-src 'self'`、无 token 401）；`token_query_sets_cookie_and_redirects` 断言首页 CSP 带 32 位十六进制 nonce、与 meta 一致、两次响应不同。
- 单元测试：`markdown::tests::table_alignment_uses_class_not_inline_style`、`serve::token::tests::nonce_is_32_hex_and_differs`。
- CodeMirror 仍在 CSP 下工作：`make web` 后开 `crew serve` 打开档案 tab，`crew-verify web console` 为 `[]`、`.cm-content` 存在；nonce 从 `<meta name="crew-style-nonce">` 读出后交给 `EditorView.cspNonce`（`web/src/editor/nonce.ts`）。
- **网页侧的验收走 verify-crew 的档案旅程**（`.claude/skills/verify-crew/references/features/staff.md` 的「档案编辑器（实时预览）」一节）：打开即编辑器、没有视图切换、`Ctrl/⌘+E` 不切换也不写 `localStorage`；编辑区水平居中（宽窗 760–820px、左右留白差 ≤ 2px），窄窗占满；空文件保存即新建；光标离开后标记不可见、回来可见；`•` 列表、任务复选框、表格部件、wikilink 部件、只显示文字的链接、`---` 分隔线；原始 HTML 按文本显示；点复选框改源码并可撤销；LF / CRLF 字节保真；409 冲突；控制台为 `[]`（含无 CSP 违规）。这些断言原先放在 `scripts/e2e-livepreview.mjs` 里，那份脚本依赖旧 `web/app.js` 暴露的 `window.state` / `window.activeView`，React 版没有等价物，已删除，断言并进 verify-crew（留在 `cargo test` 之外的 `crew-verify web` 里）。
