# 员工列表与员工页

用户在主界面看到“这个目录里有哪些员工”，点进一个员工看它的档案、记忆、日志；有 lint 问题时详情页顶部会出警告条。这是 crew 的落地页，也是进入其他功能的地方。

## Sub-features

- `staff-list` 左侧列出可用员工（名字 + 头衔），并显示“在岗 (N)”的实例数。
- `staff-layout` 左栏占满左侧整个高度（用户 2026-11-30，像 herdr app）：顶部 `.aside-head` 是收起按钮 `#aside-toggle` 和应用名 `crew`，顶栏 `header` 只盖右侧主区（标签栏、＋、改动侧栏的分支按钮与开关；招聘按钮 `#hire` 2026-12-09 起在左栏「员工档案」节标题行右端）。两者都是 40 px 高（视觉稿 2026-12-01，原 48 px）、下边线连成一条。设置、协作图、lint、帮助四个图标与搜索框一起在左栏底部，左栏收起时跟着收起（用户 2026-12-01：不挪到顶栏，入口靠展开左栏或快捷键）。收起后左栏 `hidden`，`#aside-toggle` 和 `crew` 换到顶栏左端（页面上始终只有一个 `#aside-toggle`，`aria-expanded` 分别是 `true` / `false`）；用键盘按的话焦点跟到另一个按钮上；收起状态存 `localStorage["crew-aside-collapsed"]`，刷新后还在。判据：`aside` 的 `top` 是 0、高度等于视口，`header` 的 `left` 等于左栏宽度，`.aside-head` 与 `header` 的 `bottom` 相等；`crew-verify web click --selector '#aside-toggle'` 后 `header` 的 `left` 变成 0。驱动的视口固定 1400×900，要量 1280×800 / 窄窗口参照 2026-11-30 的脚本 `crew-rs-runs/2026-11-30-senior-fe-full-height-sidebar/evidence/logs/shots.mjs`（仓库外）。顶栏高度固定 40 px，不随窗口宽度变化；标签挤到 88 px 就横向滚动（两端 `mask` 渐隐）。
- `staff-search` 左栏底部的搜索框 `#search` 按名字/头衔过滤列表（WK3 起从顶栏挪下来，id 不变；顶栏的宽度留给标签页）。左栏收起时按 `/` 会先展开左栏再聚焦它。
- `staff-select` 点一行进入员工页；**每个员工一个**常驻的整页标签页（交互模型 v2 O2）：这个员工的已经开着就切过去，没有就新开一个，别的员工页不动；地址变成 `#staff/<name>`。员工页自己持有详情和档案 / 记忆 / 日志 / 高级的小标签（换到别的员工页再回来，小标签还在原处）。
- `staff-unsaved-tabs` 改了不保存 → 切到终端标签页再切回员工标签页，内容还在、不弹确认（未保存检查只剩关员工标签页、删除员工两处：员工页每个员工一个，不再有「换员工」）。只问**这个员工**的修改：alice 有未保存的修改时，关干净的 bob 页、删除 bob 都不问；关 alice 页时对话框写「alice 的 PROFILE.md 有未保存的修改，确定放弃吗？」（V1 评审 U1）。
- `staff-tabs` 员工页有档案、记忆、日志、高级四个标签（不带计数；「高级」里是 profile.toml 表单）；lint 不占标签，有问题时详情页顶部出警告条（见 `lint.md`）。
- `staff-keys` 键盘：左栏的 `j` / `k` 键盘导航（移动高亮 `#staff .row.cursor`、`Enter` 打开高亮）2026-12-03 已删除——`j` / `k` 在左栏不再产生任何命令，也不吞键，`#staff .row.cursor` 不存在、`.sel` 不变。员工行仍可 Tab 聚焦，行有焦点时 `Enter` / 空格等于点一下（与在岗实例行一致），这不是 `j` / `k` 导航。`/` 聚焦搜索框，`?` 开帮助，`Esc` 让出编辑区焦点；`Ctrl/⌘+S` 是全局的，焦点在员工列表或搜索框里也保存当前文档——只存当前可见的那个员工页的档案（每个员工一个员工页，看不见的不接）。
- `staff-bad-hash` 地址里的 `#staff/<坏转义>`（例如 `#staff/%E0`）当作没有选中员工，页面照常可用。
- `staff-lint-mark` 有 lint 问题的员工在左栏行末带一个警告图标（`span.st.b` 里是 lucide 的 `svg`，悬停约 0.4 秒后 `.tooltip` 是问题数；`aria-label` 同一句）。
- `staff-row-menu` 右键员工行弹自定义菜单（用户 2026-11-30）：`#ctx-menu`（`role="menu"`，`aria-label` 是「<名字> 的操作」）里是「编辑档案」（`[data-id="edit"]`，选中该员工并切到「档案」标签）和「删除…」（`[data-id="delete"]`，danger；打开与员工页右上「删除…」相同的 `DeleteDialog`，输入员工名才能提交，走 `hire.md` 的删除接口）。Esc 关、↑↓ 走项（跳过禁用项）、Enter 选中、点外面关、不出视口；行本身可聚焦，`Shift+F10` 或菜单键也能开。输入框与编辑器里的右键仍是系统菜单（`web/src/shell/nativeMenu.ts`）。
- `staff-order` 员工列表可以拖动调序（用户 2026-11-30）：拖动中被拖的行带 `.dragging`，目标行带上沿 / 下沿强调线；顺序存 localStorage 的 `crew-staff-order`（整列表一个，刷新、重开 app 后还在），新出现的员工排在已记录项之后，删掉的员工在写回时清掉；搜索过滤只影响显示，顺序仍按整列表算。键盘等价：行可聚焦，Alt+↑/↓ 调序并用 toast 播报新位置，`aria-keyshortcuts` 写在行上。行仍能用 Tab 聚焦，但 Enter / 空格不再打开员工（随 2026-12-03 的删除一起去掉）。
- `staff-profile-editor` 档案标签就是实时预览编辑器：标记隐藏、列表 `•`、任务复选框、表格与 wikilink 部件，保存后写回 PROFILE.md，磁盘被别处改过时报 409 冲突（重新载入 / 查看差异 / 覆盖）。断言清单见下面「档案编辑器（实时预览）」一节。
- `staff-profile-edit` 员工页「高级」标签改 profile.toml 的字段（面板常驻、切标签不丢未保存内容；不碰 PROFILE.md）。头部没有“编辑 profile”按钮，也没有弹层。
- `staff-cli` `crew staff` 列员工，`crew staff <name> --json` 看单个员工的完整字段。
- `staff-follow` 员工数据在 app 之外变了（CLI、MCP、手改文件），左栏与 lint 自己跟上，不用重开、不靠获焦（PLAN §4.35，ADR 0005）：serve 监听 `<CREW_HOME>/staff/` 与 `config.toml`，经 stdio 推 `EVENT` 帧、外壳转成 `serve-event`；替身里由 `/api/events/ws` 代替。页面这一半是 EV4（`web/`），没合进来之前只能验到「替身收到了事件」。

## How to get to it (user POV)

- 网页：打开 serve 地址，左侧“员工 (N)”列表；左栏底部的搜索框；点行进入员工页。
- CLI：`crew staff`、`crew staff <name> --json`。

## Driving it with crew-verify

Preconditions:

- 本 run 由 `crew-verify launch` 建立，`crew-verify doctor` 全绿（基线员工 `alice`、`bob`）。
- 网页驱动已 `crew-verify web start`。

- **看列表。** 打开页面。跑 `crew-verify web open` 与 `crew-verify web text --selector '#staff'`。文本里出现 `alice` / `验证样例员工` 与 `bob` / `lint 样例员工`。
- **CLI 同一事实。** 跑 `crew-verify cli -- staff --json`。数组里两个对象，含 `agent`、`scope`、`title`、`memory_entries`；退出码 0。
- **搜索过滤。** 在搜索框输入 `ali`。跑 `crew-verify web fill --selector '#search' --value 'ali'`，再 `crew-verify web eval --js "Array.from(document.querySelectorAll('#staff .row')).map(r=>r.dataset.name)"`。结果只有 `["alice"]`；清空搜索后恢复两行。搜索框里按 `Enter` 直接进第一个可见员工，焦点回到页面（`document.activeElement.tagName` 是 `BODY`）。
- **键盘导航已删。** 行仍能用 Tab 聚焦（焦点框是正常的 `:focus-visible` 外框，不是旧的 `.cursor` 内阴影），但 `j` / `k` 不移动、不打开：跑 `crew-verify web press --key 'j'` 三次、`--key 'k'` 两次，`crew-verify web eval --js "document.querySelector('#staff .row.sel')?.dataset.name"` 一直是当前员工页那一行（没有员工页时没有 `.sel`），`document.querySelector('#staff .row.cursor')` 是 `null`，`location.hash` 不变、标签数不变。Alt+↑/↓ 调序仍可用；行有焦点时 `Enter` / 空格仍打开该员工（与在岗实例行一致，`location.hash` 变成 `#staff/<名字>`）。
- **右键菜单。** `crew-verify web rightclick --selector '#staff .row[data-name="alice"]'` 后 `crew-verify web aria --selector '#ctx-menu'` 是 `menu "alice 的操作"` + `menuitem "编辑档案"` + `menuitem "删除…"`（可点，不是 `[disabled]`）；`crew-verify web press --key Escape` 后 `document.querySelectorAll('#ctx-menu').length` 是 0。键盘：点行 → `crew-verify web press --key 'Shift+F10'` → 焦点在「编辑档案」→ `crew-verify web press --key Enter` → `#staff/alice`、`.tabs .on` 是「档案」。系统菜单：用 `eval` 派发 `contextmenu` 再读 `defaultPrevented`，行是 `true`、`#search` 是 `false`。
- **右键删除（成功路径）。** 先招一个一次性的 `dave`（`crew-verify cli -- hire dave --agent pi --title '删除样例'`），拖动它到列表前面（`crew-staff-order` 里有 `dave`）；点 `dave` 进 `#staff/dave`，再右键它 → `crew-verify web click --selector '#ctx-menu [data-id="delete"]'`，弹层标题是「删除员工 dave」。先 `crew-verify web fill --selector 'dialog[open] input' --value 'da'`：`dialog[open] .btn.danger` 的 `disabled` 是 `true`（名字不匹配不能提交）。改成 `dave` 后点「删除」：toast「已删除员工 dave」、`#staff .row[data-name="dave"]` 数量 0、主区回到空状态（`main` 含「从左栏选一个终端，或按 Ctrl+Shift+T 新开 shell。」）、`localStorage.getItem("crew-staff-order")` 里不再有 `dave`。
- **右键删除（被拒路径）。** 用 `--hc-fixture references/hc-fixtures/flow` 起的 run（`alice` 有在岗实例 `t14m`），右键 `alice` → 删除… → 输入 `alice` → 点「删除」：弹层**不关**，`dialog[open] .dlg-err` 里有服务端 message 与「提示：」+ hint；`Escape` 关掉后 `crew-verify cli -- staff --json` 里 `alice` 还在。
- **员工页的删除入口仍可用。** 选中 `x` → 右上「删除…」→ 输入 `x` → 「删除」：同一个弹层、同样的 toast，左栏里 `x` 消失。
- **拖动调序。** `crew-verify web drag --from '#staff .row[data-name="bob"]' --to '#staff .row[data-name="alice"]' --pos 60,4` 后 `crew-verify web eval --js 'Array.from(document.querySelectorAll("#staff .row")).map((r) => r.dataset.name)'` 是 `["bob","alice"]`、`localStorage.getItem("crew-staff-order")` 是 `bob,alice`；`crew-verify web open` 刷新后顺序不变。键盘：点一行后 `crew-verify web press --key 'Alt+ArrowDown'`，顺序变了、`#toast-msg` 是「已把 <名字> 移到第 N 位」。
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
  - **切语言不丢未保存内容（review-w S1 回归）。** 顶栏的 `#lang` 已删（用户 2026-11-29），语言只能在设置页改；有未保存内容时点左栏底部的 `#settings` 会先弹「未保存」确认，所以在网页上已经走不到「编辑器开着时切语言」。这条回归现在由 `web/src/widgets/docPane.test.ts` 守住（载入不依赖 `t`）。网页上只验证入口：在档案编辑器里改一段不保存 → `crew-verify web click --selector '#settings'` → `crew-verify web console` 里有一条 `dialog(confirm): PROFILE.md 有未保存的修改，确定放弃吗？`（驱动对确认框一律点「确定」，所以随后到了 `#settings`，改动被放弃；用户点「取消」会留在原页）。
  - **控制台。** `crew-verify web console` 为 `[]`（含没有 CSP 违规）。改完记得把 PROFILE.md 复原，免得影响后面的旅程。
- **外部改动跟上（`staff-follow`）。** 页面开着、不点不动，另开终端用同一个 run 的 CLI：`crew-verify cli -- hire carol --agent pi --title '事件样例'` → `crew-verify cli -- rename carol carla` → `crew-verify cli -- mem carla add --title t '一条记忆'` → `crew-verify cli -- delete carla --confirm carla`。每一步之后 2 s 内：`crew-verify web serve-events` 多一条且 `payload` 逐字是 `{"topic":"staff"}`（一步一条；同一步多于一条要查）；EV4 合进来之后，`crew-verify web eval --js "Array.from(document.querySelectorAll('#staff .row')).map(r=>r.dataset.name)"` 跟着变（截图留证）。之后 60 s 不动，`web serve-events` 条数不变（无自激）；全程 `crew-verify web console` 是 `[]`。数据在 9P / drvfs（例如 `/mnt/c`）上时不会有事件，serve 的 stderr 有一行 `reports no file events`，这是预期（DESIGN 第 34 条）。
- **lint 标记（顺带确认）。** `bob` 行末有警告图标、`alice` 没有：跑 `crew-verify web eval --js "!!document.querySelector('#staff .row[data-name=\"bob\"] span.st.b svg')"` → `true`，同名查询 `alice` → `false`。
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
