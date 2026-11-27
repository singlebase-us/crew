# 员工列表与员工页

用户在主界面看到“这个目录里有哪些员工”，点进一个员工看它的档案、记忆、日志；有 lint 问题时详情页顶部会出警告条。这是 crew 的落地页，也是进入其他功能的地方。

## Sub-features

- `staff-list` 左侧列出可用员工（名字 + 头衔），并显示“在岗 (N)”的实例数。
- `staff-search` 顶栏搜索框按名字/头衔过滤列表。
- `staff-select` 点一行进入员工页，地址变成 `#staff/<name>`。
- `staff-tabs` 员工页有档案、记忆、日志、高级四个标签（不带计数；「高级」里是 profile.toml 表单）；lint 不占标签，有问题时详情页顶部出警告条（见 `lint.md`）。
- `staff-keys` 键盘：`j` / `k` 选下一个 / 上一个员工（没有选中时 `j` 从第一个、`k` 从最后一个开始），`/` 聚焦搜索框，`?` 开帮助，`Esc` 让出编辑区焦点；`Ctrl/⌘+S` 是全局的，焦点在员工列表或搜索框里也保存当前文档。
- `staff-bad-hash` 地址里的 `#staff/<坏转义>`（例如 `#staff/%E0`）当作没有选中员工，页面照常可用。
- `staff-lint-mark` 有 lint 问题的员工在左栏行末带一个 `▲`（`title` 是问题数）。
- `staff-profile-editor` 档案标签就是实时预览编辑器：标记隐藏、列表 `•`、任务复选框、表格与 wikilink 部件，保存后写回 PROFILE.md，磁盘被别处改过时报 409 冲突（重新载入 / 查看差异 / 覆盖）。断言清单见下面「档案编辑器（实时预览）」一节。
- `staff-profile-edit` 员工页「高级」标签改 profile.toml 的字段（面板常驻、切标签不丢未保存内容；不碰 PROFILE.md）。头部没有“编辑 profile”按钮，也没有弹层。
- `staff-cli` `crew staff` 列员工，`crew staff <name> --json` 看单个员工的完整字段。

## How to get to it (user POV)

- 网页：打开 serve 地址，左侧“员工 (N)”列表；顶栏搜索框；点行进入员工页。
- CLI：`crew staff`、`crew staff <name> --json`。

## Driving it with crew-verify

Preconditions:

- 本 run 由 `crew-verify launch` 建立，`crew-verify doctor` 全绿（基线员工 `alice`、`bob`）。
- 网页驱动已 `crew-verify web start`。

- **看列表。** 打开页面。跑 `crew-verify web open` 与 `crew-verify web text --selector '#staff'`。文本里出现 `alice` / `验证样例员工` 与 `bob` / `lint 样例员工`。
- **CLI 同一事实。** 跑 `crew-verify cli -- staff --json`。数组里两个对象，含 `agent`、`scope`、`title`、`memory_entries`；退出码 0。
- **搜索过滤。** 在搜索框输入 `ali`。跑 `crew-verify web fill --selector '#search' --value 'ali'`，再 `crew-verify web eval --js "Array.from(document.querySelectorAll('#staff .row')).map(r=>r.dataset.name)"`。结果只有 `["alice"]`；清空搜索后恢复两行。搜索框里按 `Enter` 直接进第一个可见员工，焦点回到页面（`document.activeElement.tagName` 是 `BODY`），随后 `j` / `k` 立刻可用。
- **键盘选员工。** 跑 `crew-verify web press --key 'j'` 三次、`crew-verify web press --key 'k'` 两次，每次用 `crew-verify web eval --js "document.querySelector('#staff .row.sel')?.dataset.name"` 看选中行：`j` 走到最后一个就停住，`k` 回到第一个。
- **进入员工页。** 点 `alice` 那行。跑 `crew-verify web click --selector '#staff .row[data-name="alice"]'` 与 `crew-verify web text --selector 'main .head'`。标题是 `alice · 验证样例员工`，meta 行含 `pi`、`scope global`、`记忆 0 条`；`crew-verify web url` 是 `#staff/alice`（token 已遮掉）。
- **标签页。** 依次点四个标签。跑 `crew-verify web click --role tab --name '档案'`、`… --name '记忆'`、`… --name '日志'`、`… --name '高级'`。每次正文切到对应内容（档案是 CodeMirror 编辑器，记忆是输入框 + 条目表，日志是变更表，高级是 profile.toml 表单）。没有 lint 标签。
- **档案编辑器（实时预览）。** 先用一个临时文件把 run 里的 `crew/staff/alice/PROFILE.md` 写成覆盖全部规则的内容（标题、`- ` 列表、`- [ ]` / `- [x]` 任务、`**粗**`、`*斜*`、`` `code` ``、`[链接](https://example.com)`、GFM 表格、`---`、`>` 引用、`[[bob]]`、`[[alice|改名显示]]`、围栏代码块、`<img onerror=alert(1)>`），然后点「档案」标签。逐条：
  - **打开即编辑器，没有第二种视图。** `crew-verify web eval --js "({content: !!document.querySelector('.cm-content'), mode: localStorage.getItem('crew-editor-mode')})"` → `content` 为 true、`mode` 为 null；按 `ControlOrMeta+e` 后 `location.hash` 与编辑器文本都不变、`localStorage` 仍没有 `crew-editor-mode`。页面上也没有“源码/阅读”切换按钮。
  - **整页就是文档。** 编辑区没有自己的边框、底色和滚动条，正文区撑满标签下方的整页，滚动只发生在 `main` 上：`crew-verify web eval --js "(()=>{const h=document.querySelector('.cm-host[data-kind=\"profile\"]'),s=h.querySelector('.cm-scroller'),m=document.querySelector('main'),r=h.getBoundingClientRect();return {border:getComputedStyle(h).borderTopWidth+'/'+getComputedStyle(h).backgroundColor, scrollerInner:s.scrollHeight-s.clientHeight, mainScrollable:m.scrollHeight-m.clientHeight, barSticky:getComputedStyle(document.querySelector('.doc-bar')).position, barTop:Math.round(document.querySelector('.doc-bar').getBoundingClientRect().top)}})()"` → `border` 是 `0px` 且背景透明、`scrollerInner` 是 0（长文档也一样）、`mainScrollable` > 0、`barSticky` 是 `sticky`、滚到页面底部时 `barTop` 仍等于 `main` 的顶边。
  - **点正文下方空白。** 换一个只有两行的短档案，点编辑器下半部分的空白：`crew-verify web click --selector '.cm-host[data-kind="profile"] .cm-content' --pos 400,300`，再 `crew-verify web eval --js "(()=>{const l=document.querySelectorAll('.cm-host[data-kind=\"profile\"] .cm-line');return {lines:l.length, last:l[l.length-1].textContent}})"` —— 光标应在最后一行（`document.activeElement` 在编辑器里、`.cm-cursor` 可见），直接键入的字会追加到文末而不是插在中间。
  - **居中。** `crew-verify web eval --js "(()=>{const r=document.querySelector('.doc-pane').getBoundingClientRect();return {w:Math.round(r.width), left:Math.round(r.left), right:Math.round(innerWidth-r.right)}})()"` → `w` 在 760–820 之间、`left` 与 `right` 相差 ≤ 2。窄窗要占满：`crew-verify web` 的视口固定 1400×900（`scripts/web.mjs` 的 `newContext`），量窄窗得临时把那里的宽度改小再 `web stop` / `web start`，或者手工用 Playwright 看一次。
  - **隐藏标记。** 把光标放到标题行下面一行，`crew-verify web eval --js "Array.from(document.querySelectorAll('.cm-line')).slice(0,4).map(l=>l.textContent)"` → 首行是 `简介` 而不是 `# 简介`；`**粗**` 那行只剩 `粗`。点回标题行，`#` 又出现。
  - **部件。** 同一次 eval 里：`document.querySelectorAll('.cm-bullet').length` ≥ 1（`•`）、`.cm-task` 是 2 个、`document.querySelectorAll('.cm-table th').length` 是 2、`Array.from(document.querySelectorAll('a.cm-wikilink')).map(a=>[a.textContent,a.getAttribute('href')])` 得到 `[["bob","#staff/bob"],["改名显示","#staff/alice"]]`、`.cm-hr` 存在、链接那行只显示 `链接`（`a.cm-link` 的 `textContent` 里没有 `https://`）。
  - **原始 HTML 不渲染。** `document.querySelectorAll('.cm-content img').length` 是 0，且那一行文本里有 `<img` 原文。
  - **点复选框。** `crew-verify web click --selector '.cm-task input' --index 0`（或点到第一个框），再 `crew-verify web eval --js "document.querySelector('.cm-content').textContent.includes('[x]')"` → true，且 `.doc-bar .dot[data-dirty]` 不再 hidden；`crew-verify web press --key 'ControlOrMeta+z'` 后回到 `[ ]`。
  - **wikilink 跳转。** 点 `a.cm-wikilink` 第一个，`crew-verify web url` 变成 `#staff/bob`。
  - **字节保真（LF）。** `crew-verify web click --name '保存' --exact`（有脏才可点）；先在 run 目录 `md5sum crew/staff/alice/PROFILE.md` 记下来：不改内容直接刷新页面再保存不该发请求，文件 md5 不变；改一个字保存后，`cmp` 出来的差异只有那一处。
  - **字节保真（CRLF）。** 用 `printf` 写一个全 CRLF 的 PROFILE.md（`sed -i 's/$/\r/'` 之类），重新加载后只加一行并保存，`od -c crew/staff/alice/PROFILE.md | head -3` 里每个换行仍是 `\r \n`。
  - **409 冲突。** 在编辑器里改一行但不保存，另开终端 `printf -- '\n- 别处加的一行\n' >> crew/staff/alice/PROFILE.md`，再点「保存」。`crew-verify web text --selector 'dialog[open]'` 里是 `文件已被别处修改` + serve 的原文 + `提示：`；磁盘上仍是别处改的那版（`grep -c '别处加的一行' crew/staff/alice/PROFILE.md` 为 1）。点「查看差异」，`.diff` 里出现 `− 磁盘上的最新版本` 与折叠行；点「用我的版本覆盖」→ toast `PROFILE.md 已保存`、`grep -c '别处加的一行'` 变成 0。
  - **切语言不丢未保存内容（review-w S1 回归）。** 在档案编辑器里改一段不保存（`.doc-bar .dot[data-dirty]` 显示），先 `crew-verify web eval --js '(()=>{const f=window.fetch;window.__reqs=[];window.fetch=(...a)=>{window.__reqs.push(String(a[0]));return f(...a)};return true})()'` 挂上计数，再点 `crew-verify web click --selector '#lang'`。断言 `crew-verify web eval --js '(()=>{const t=document.querySelector(".cm-host[data-kind=\"profile\"] .cm-content").textContent;return {lang:document.documentElement.lang, dirty:!document.querySelector(".doc-bar .dot[data-dirty]").hidden, reqs:window.__reqs}})()'` 里 `lang` 从默认的 `zh-CN` 变成 `en`、`dirty` 仍为 true、`reqs` 里没有 `/docs/profile`（有 `/api/instances` 轮询是正常的），且编辑器文本与切换前逐字相同。再点一次回到中文（后面的步骤按中文文案写）。
  - **控制台。** `crew-verify web console` 为 `[]`（含没有 CSP 违规）。改完记得把 PROFILE.md 复原，免得影响后面的旅程。
- **lint 标记（顺带确认）。** `bob` 行末有 `▲`、`alice` 没有：跑 `crew-verify web eval --js "document.querySelector('#staff .row[data-name=\"bob\"]').innerText"`。
- **改档案字段。** 点「高级」标签、改头衔、保存。跑 `crew-verify web click --role tab --name '高级'`、`crew-verify web fill --label '头衔' --value '验证样例员工（改）' --in '#main'`、`crew-verify web click --selector '#advanced-save'`。toast 是 `profile.toml 已保存`。
- **逐键输入不抢焦点。** `web fill` 一次性填值会掩盖「每次按键都触发 effect」这类问题，所以另做一步：切到「高级」标签后先确认焦点在「头衔」（`web eval --js 'document.activeElement.closest(".field").querySelector(".lbl").textContent.trim()'` 是 `头衔`），再 `crew-verify web click --label 'model' --in '#main'` 后逐键 `crew-verify web press --key o` / `p` / `u` / `s`，然后断言 `model` 是 `opus`、头衔没变（不含 `pus`）、焦点仍在 `model` 字段。修好前的症状是 model 只得到 `o`，`pus` 被追加到头衔后面。
- **确认落盘。** 跑 `crew-verify cli -- staff alice --json`。`title` 变成 `验证样例员工（改）`。
- **证据。** `crew-verify web shot --out staff/page.png`，把上面两条命令的输出 `tee` 到 `evidence/logs/staff.log`。

## Gotchas

- profile.toml 表单在「高级」标签里，不在弹层：字段用 `--in '#main'`，保存按钮用 `--selector '#advanced-save'`。文档标签页的 `#save-btn` 即使面板隐藏也还在 DOM 里，两个按钮中文都叫“保存”，按名字点会 strict violation。
- 要明确指档案编辑器时写 `.cm-host[data-kind="profile"] .cm-content`。
- 「高级」里保存会**重写整个 profile.toml**，手写注释不保留（页面上也这么写）。要保留注释就改 `PROFILE.md` 之外的字段时用 `crew hire --from` 或手写文件后 `crew lint`。
- 编辑器的断言原先在 `scripts/e2e-livepreview.mjs` 里（那份脚本依赖旧 `web/app.js` 暴露的 `window.state` / `window.activeView`，React 版没有等价物，已删除）。现在就是上面「档案编辑器（实时预览）」那组步骤；改 `web/src/editor/` 或 `widgets/DocPane.tsx` 就按它跑一遍。
- 员工详情在进入员工页时抓取一次；用 CLI 改了某个员工后，页面不会自动刷新，要 `crew-verify web open` 重新加载（或重新点行）。
- `crew staff` 只列“当前目录可用”的员工：`scope = project` 且 projects 不匹配这个目录的员工不会出现。验证时从 run 的项目根（默认仓库根）启动。
- 左侧“在岗 (N)”来自 `/api/instances`，假 hc 下通常是 0 与“没有在岗实例”，这不是故障。
