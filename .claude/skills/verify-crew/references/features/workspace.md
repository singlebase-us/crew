# 工作区（标签页 + 分屏）

主区是一个工作区（PLAN §4.26，DESIGN 第 28 条）：分屏标签页里的每个格子放一个终端或协作图，每格上方有一条标题栏；员工页、设置是整页标签页（WK3 起常驻）。标签栏在主区顶栏里（`.sheet-tabs` + 滚动区外的 `#new-tab`），员工搜索框 `#search` 与设置 / 协作图 / lint / 帮助四个图标在左栏底部。工作区为准，地址栏是聚焦内容的镜像；布局存 cookie `crew-ws-<项目根的 FNV-1a>`，刷新后还原。

## Sub-features

- `ws-split` 左栏实例行 / 组头右键「向右分屏打开」「向下分屏打开」（`#ctx-menu [data-id="split-right"|"split-down"]`）：聚焦的格子一分为二，新格子在右 / 下、拿到焦点；已经开着的终端只切过去不再拆（同一终端全工作区只开一次）；一页最多 8 格，满了就换掉聚焦的格子。
- `ws-layout` 每格按模型算出的矩形绝对定位（`.split-pane`，平铺）；`data-cols` / `data-rows` 与各自 `.term-host` 的像素尺寸一致；拆分后原来的格子不重连（`.term-stage[data-state]` 一直 `live`，假 hc 回显的是一条 `resize`）。
- `ws-focus` 点一格 = 聚焦它（`data-focused="true"`，地址栏跟着变成 `#term/<地址>`）；键入只进聚焦的格子。
- `ws-title` 标题栏 `.pane-title[data-pane]`：名字（title 为主名，地址在悬浮提示；shell 格名字前有 `.pane-kind`「shell」标签）· cwd · 状态图标 · `button[data-split="right"|"down"]`（WK4 起 = 在这个格子里新开一个 shell）· `button[data-closes="detach"|"end"]`（查看格「×」/ shell 格电源图标）。右键标题栏：「向右 / 向下分屏打开协作图」（`flow-right` / `flow-down`）、终端的「退出」（`stop`，不确认，和左栏同一个动作）、「关闭面板」（`close`）。
- `ws-close` 「×」、右键「关闭面板」、Ctrl+Shift+W 关闭聚焦的格子：查看格只断开（hc 那边终端照常运行，`hc.log` 里没有 `kill`），兄弟补位、焦点给补位的那一格；Ctrl+W 照常发给程序（`input 17`）。shell 格（`data-closes="end"`）关闭 = 结束它，见 `ws-shell-close`。
- `ws-new-shell` 「＋」`#new-tab`、Ctrl+Shift+T、标题栏的「向右 / 向下分屏」都新开一个 shell（`POST /api/terminals`，`hc.log` 里是一次 `run`）：新标签页里出现一个终端格，左栏「Shell」一组多一行。起点目录 = 聚焦终端的 cwd（`hc.log` 的 `run` 参数里带 `--cwd <那个目录>`）；聚焦协作图 / 员工页 / 设置时省略 `--cwd`（服务端用项目根）。开不出来时弹常驻错误 toast「没能新开 shell：<message>（提示：<hint>）」。
- `ws-shell-group` 左栏在岗树下面的「Shell」一组（`#shell-head` / `#shells`）：每行是等宽的名字（`shell-1`）加淡色 cwd，`data-address` 与实例行一样；点开就是那个 shell 格，右键菜单和实例行一样（没有「打开档案」）。`/api/instances` 的 `shells` 读不到时这一组只有一行「读不到 Shell 列表。」。
- `ws-shell-close` shell 格的关闭按钮是电源图标（`button[data-closes="end"]`，`aria-label`「关闭并结束这个 shell」），点下去不确认：格子立刻移除，`hc.log` 里出现 `get <地址>`（serve 校验 argv）和 `kill <地址> --json`，`hc ls --label crew.shell=1` 里不再有它。对照：员工终端的格子是「×」（`data-closes="detach"`），关掉之后 `hc ls` 里那个员工终端仍在、`hc.log` 没有 `kill`。
- `ws-shell-tab-confirm` 关一个里面有 shell 格的标签页先弹确认框（`dialog[open]`，标题「关闭这个标签页？」，正文列出会一起结束的 shell 名字）：取消 → 标签页还在、`hc.log` 没有新的 `kill`；确认 → 标签页关掉、shell 被结束。只有查看格的标签页直接关，不问。
- `ws-history` 每次连接都带 `history=5000`（`/api/terminals/<地址>/ws?...&history=5000`，见 `hc.log` 里 attach 的控制帧）：切走再切回停放的标签页，向上滚能看到切走之前的输出（假 hc 回放的是固定画面，这条要用真实 hc 验）。
- `ws-end` 标题栏右键「退出」：同一帧移除这一格，`hc.log` 有 `kill <地址> --json`，没有确认框、没有 toast。
- `ws-divider` 分隔条 `.pane-divider[data-dir="r"|"c"]`（`role="separator"`、`aria-valuenow` 百分比）：拖动改比例，松手写 cookie；双击回一半；方向键、Home / End / Enter 见 `PLAN §4.26`。
- `ws-park` 去员工页 / 设置：分屏标签页 `hidden`，里面的终端停放（`.term-stage[data-state="idle"]`，`hc.log` 里那条连接 `close`）；回来重新 `live`。
- `ws-tabs` 顶栏的标签栏 `.sheet-tabs`（视觉稿 2026-12-01：26px 高、贴顶栏下沿，顶栏 40px）：每个标签页是 `.sheet-tab[data-sheet][data-active][data-dirty]`（选中的带 `on`，下沿 2px 强调色），里面是 `.sheet-tab-glyph`（`❯` 终端 / `❏` 员工页 / `◇` 协作图 / `⚙` 设置）、`button.sheet-tab-name`（名字：员工页 title 加员工名、终端用左栏的叫法、协作图 / 设置是界面文案）和 `button.sheet-tab-close`（槽位里是 `×`；有未保存修改时是 `.sheet-tab-dot` 圆点，悬停 / 选中让位给 `×`），末尾（滚动区外）是 `#new-tab`（＋）。点名字切标签页，点槽位关标签页。
- `ws-end-failure` 关 shell 格、关含 shell 的标签页时 `kill` 失败（404 未知地址 / 502 hc 失败），要弹常驻错误 toast：`#toast` 有 `err` 类、`#toast-msg` 是「结束终端失败：<message>（提示：<hint>）」；格子 / 标签页已经先消失，终端若还在左栏会恢复（乐观退出）。WK4 评审 I1 之前这里什么都不弹——`App` 读不到自己返回值里提供的 toast context。做法：`web eval` 给 `window.fetch` 装一个桩，把 `POST /api/terminals/<地址>/kill` 换成一个 404 响应体（`{"error":"hc has no terminal <地址>","hint":"…"}`），再关那个 shell 格。
- `ws-tab-keys` Ctrl+Tab / Ctrl+Shift+Tab 按标签栏顺序切、到头绕回；这两个组合键在任何平台都用 Ctrl（macOS 上 Cmd+Tab 归系统），捕获阶段一律吞掉——只有一个标签页时也不漏给终端（漏下去会变成 `0x09`，等于替用户按了 Tab）；Ctrl+Shift+T 新开一个 shell 标签页（WK4，`#new-tab` 的 `aria-label` 是「新建标签页（新 shell）」，同 `ws-new-shell`）；Ctrl+T、单按 Tab 照旧发给终端里的程序。
- `ws-tab-unsaved` 员工标签页改了不保存 → 切到别的标签页再切回，内容还在、没有确认框（员工页常驻）；只有在员工标签页里换员工、或者关掉员工标签页时才问。
- `ws-open-tab` 左栏行右键「新标签页打开」（`#ctx-menu [data-id="open-tab"]`）新开一个标签页放这个终端；已经在工作区里的终端只切过去。
- `ws-open-mark` 已经在工作区里的终端，左栏行上有 `data-open="1"` 与小圆点 `.open-mark`，行的 `title` 末尾是「已打开」。
- `ws-icons` 设置、协作图、lint、帮助四个 26px 图标常驻左栏底部（`.aside-foot .aside-acts`，`#settings` / `#flow-link` / `#lint-badge` / `#help` 全页各一个）；左栏收起时跟着收起，顶栏只剩展开按钮、`crew`、标签、招聘。lint 槽位三态同宽：`▲ N` / `✓` / `▲ ?`。
- `ws-drag-split` 把左栏一行拖到某一格的边缘 = 在那一格按那个方向拆开、打开这个终端（`web drag --from '#instances .row[data-address="t15a"]' --to '.split-pane[data-content="term:t14m"]' --pos 970,380`）：拖动中落点那一半亮起来（`.pane-drop[data-side="right"]`），松手后两格各占一半、新格拿焦点；`hc.log` 里被拖进来的地址恰好一条 `terminal.attach`，原来那一格不重连。等价操作是同一行的右键「向右分屏打开 / 向下分屏打开」（`split-right` / `split-down`）。
- `ws-drag-tabs` 拖 `.sheet-tab` 换顺序（拖动中 `data-drag="1"` 淡化，落点 `data-drop="1"` 左沿一条强调线）：指针在目标标签的左半边就排到它前面、右半边排到后面；松手后 `web open --url "$URL"` 刷新，顺序不变（cookie 里 `sheets` 的次序）。等价操作：标签右键「标签页左移 / 右移」（`#ctx-menu [data-id="move-tab-left"|"move-tab-right"]`，到头禁用）、标签名上 Alt+← / Alt+→。
- `ws-drag-pane` 拖标题栏到另一格的边缘 = 把这一格搬过去（同标签页内换位置，或拖到别的标签页的格子上就换标签页）：xterm 元素没重建（拖之前给它打 `dataset.probe`，搬完还在），`hc.log` 里这个地址没有新的 `terminal.attach`。等价操作：标题栏右键「与左格交换 / 与右格交换」（`#ctx-menu [data-id="move-left"|"move-right"]`，到边禁用）、「移到上一个 / 下一个标签页」（`tab-prev` / `tab-next`，跳过整页标签页与已满的标签页，没有可去的地方时禁用）。
- `ws-restore` 刷新后布局、比例、焦点都还原；cookie 里的地址不在了但同名终端在（`crew revive` 接回）→ 换成新地址；都对不上 → 格子显示「这个终端已经不在了」+「关闭面板」，不握手。

## Driving it with crew-verify

Preconditions: `launch --hc-fixture references/hc-fixtures/flow`、`web start`。实测参照 2026-11-30 的证据 `crew-rs-runs/2026-11-30-senior-fe-wk2/evidence/logs/split-*.log`（仓库外）。

- `ws-split` → 点 `#instances .row[data-address="t14m"] .inst-open` → `web rightclick --selector '#instances .row[data-address="t15a"]'` → `web click --selector '#ctx-menu [data-id="split-right"]'` → 再对 `t16b` 选 `split-down` → `web eval` 读每个 `.split-pane` 的 `getBoundingClientRect()`、`.term-host` 的 `data-cols` / `data-rows` 与 `.term-stage[data-state]`（三格都 `live`）。
- `ws-close` → `web click --selector '.split-pane[data-pane="p3"] button[data-closes]'`；Ctrl+Shift+W：先点一格的 `.term-host` 再 `web press --key Control+Shift+KeyW`；`tr '\0' '\n' < hc.log | grep -c '^kill$'` 不变。
- `ws-new-shell` → 点 `#instances .row[data-address="t14m"] .inst-open`（夹具里只有 `t14m` 带 `cwd: /tmp`），焦点在终端里按 `web press --key 'Control+Shift+KeyT'` → `.sheet-tab` 数量加一、新标签页里 `.split-pane[data-content^="term:"]` 存在；`tr '\0' '\n' < hc.log | grep -A10 -m1 '^run$'` 里有 `--cwd` 和 `/tmp`。分屏按钮同理：`web click --selector '.split-pane[data-focused="true"] button[data-split="right"]'` → 同一标签页里多一格（`hc.log` 里又多一次 `run`）。焦点在协作图时按 Ctrl+Shift+T：`run` 的参数里没有 `--cwd`。
- `ws-shell-group` → `web eval --js 'Array.from(document.querySelectorAll("#shells .row")).map(r=>[r.dataset.address, r.textContent])'` 是 `[["t30s","shell-1/tmp"]]`；`document.querySelector('#shell-head').textContent` 含「Shell（1）」。
- `ws-end-failure` → 打开 `t30s` 的格子，然后装桩并关格子：`web eval --js '(()=>{const real=window.fetch;window.__kills=0;window.fetch=(u,o)=>{const s=String(u);if(s.includes("/kill")){window.__kills++;return Promise.resolve(new Response(JSON.stringify({error:"hc has no terminal t30s",hint:"reload the page; the instance list shows the addresses that can be ended"}),{status:404,headers:{"content-type":"application/json"}}));}return real(u,o);};return "ok";})()'` → `web click --selector '.split-pane[data-content="term:t30s"] button[data-closes]'` → 同一帧格子没了、`window.__kills` 是 1；`web eval --js '(()=>{const el=document.querySelector("#toast");return [el.className, el.hidden, document.querySelector("#toast-msg").textContent];})()'` 是 `["toast err", false, "结束终端失败：hc has no terminal t30s（提示：reload the page; the instance list shows the addresses that can be ended）"]`。I1 之前 `hidden` 是 `true`。
- `ws-shell-close` → 点 `#shells .row[data-address="t30s"]` 打开它 → `web eval --js 'document.querySelector(".split-pane[data-content=\"term:t30s\"] button[data-closes]").dataset.closes'` 是 `"end"`、`aria-label` 是「关闭并结束这个 shell」 → 点它 → 同一帧那个 `.split-pane` 没了；`tr '\0' '\n' < hc.log | grep -A1 -m1 '^kill$'` 是 `kill` / `t30s`。对照：打开 `t14m` 的格子 `data-closes` 是 `"detach"`，点掉之后 `hc.log` 里没有新的 `kill`。
- `ws-shell-tab-confirm` → 先把 `t30s` 开在一个新标签页里（`#shells` 行右键「新标签页打开」），再点那个标签页的 `button.sheet-tab-close` → `dialog[open]` 的标题是「关闭这个标签页？」、正文含 `shell-1`；点「取消」→ 标签页还在、`kill` 计数不变；再点一次并确认 → 标签页没了、`hc.log` 多一条 `kill` / `t30s`。
- `ws-history` → 真实 hc 下：`hc run --bg --name probe -- sh -c 'seq 1 3000; sleep 60'`，等它跑完，在网页里打开它、滚到顶，切到员工页再切回：还能向上滚到 `1`；`hc.log` 里每次 attach 的 `history` 都是 5000。
- `ws-drag-split` → 点 `#instances .row[data-address="t14m"] .inst-open` 开一格，再 `web drag --from '#instances .row[data-address="t15a"]' --to '.split-pane[data-content="term:t14m"]' --pos 970,380`（`--pos` 是相对目标元素左上角的像素，写百分比会让驱动 `die()`）→ `web eval` 读 `.split-pane` 的 `data-content` 与宽度（两格各一半）；落点高亮可以先派发一个 `dragover` 看 `.pane-drop[data-side]`。之后 `web stop` 再数 `tr '\0' '\n' < hc.log | grep -o '"terminal":"[a-z0-9]*"' | sort | uniq -c`：每个地址一条（假 hc 只在连接结束时才写日志，所以先关浏览器）。
- `ws-drag-tabs` → 开两个标签页，`web drag --from '.sheet-tab:nth-child(2)' --to '.sheet-tab:nth-child(1)' --pos 4,14` → `web eval` 读 `.sheet-tab` 顺序；`web open --url "$URL"` 之后再读一次，顺序不变。等价操作：`web rightclick --selector '.sheet-tab[data-sheet="s1"]' --pos 40,14` → `#ctx-menu [data-id="move-tab-right"]`（在第一个标签页时 `move-tab-left` 是 `disabled`）；标签名上 `web press --key 'Alt+ArrowRight'` 同样换序。
- `ws-drag-pane` → 两格时 `web drag --from '.split-pane[data-content="term:t14m"] .pane-title' --to '.split-pane[data-content="term:t15a"]' --pos 480,380` → 两格左右互换、`dataset.probe` 还在；右键标题栏的菜单里「与左格交换」在最左一格时 `disabled`、「移到上一个标签页」在第一个标签页时 `disabled`。
- `ws-divider` → `web drag --from '.pane-divider[data-dir="r"]' --to '<另一格的 .term-host>' --pos 280,300`，之后 `aria-valuenow` 变了、cookie `crew-ws-*` 里根节点的 `r` 跟着变；`web open --url "$URL"` 刷新后 `aria-valuenow` 不变。
- `ws-restore` → 用 `web eval` 写一个 cookie（`{"v":1,"active":"s1","mru":["s1"],"sheets":[{"id":"s1","f":"p2","n":{"d":"r","r":0.5,"a":{"id":"p2","c":"t","addr":"t99x","name":"alice-crew-rs"},"b":{"id":"p3","c":"t","addr":"t98y","name":"ghost"}}}]}`，名字 `crew-ws-` + 项目根的 FNV-1a）再刷新：`p2` 变成 `term:t14m` 且 `live`，`p3` 有 `.term-notice.gone`，`hc.log` 里没有 `t98y`。
- `ws-tabs` → 点 `#staff .row[data-name="alice"]`（员工页标签页）→ 点 `#instances .row[data-address="t14m"] .inst-open`（终端标签页）→ `web eval --js 'Array.from(document.querySelectorAll(".sheet-tab")).map(t=>[t.dataset.sheet, t.dataset.active, t.querySelector(".sheet-tab-name").textContent])'` 得两行，选中那行的 `data-active` 是 `"1"`、名字分别是 `验证样例员工`（title + 员工名）和 `alice-crew-rs`；点第一个 `.sheet-tab-name` 回到员工页（`.sheet.page[data-sheet]` 不再 `hidden`）。
- `ws-tab-keys` → 先确认「只有一个标签页时也不漏」：只开一个终端标签页、点一下 `.term-host`（焦点落到 `.xterm-helper-textarea`），数 `hc.log` 里 `input ` 的行数，`web press --key 'Control+Tab'` 与 `'Control+Shift+Tab'` 各按一次后行数不变；再按一次裸 `Tab`，新增一行 `input 09`（说明 Tab 本身照常发给程序）。假 hc 只在这场 attach 结束时才写 `input` 行，所以要在关掉标签页之后再读日志。开两个以上标签页后 `web press --key Control+Tab`（Playwright 的 `Control+Tab` 会被浏览器抢，实测用 `web eval` 派发 `keydown` 或直接 `web press --key 'Control+Tab'` 看 `document.activeElement` 也行；最稳的是 `web press --key 'Control+Shift+KeyT'` 看 `.sheet-tab` 数量加一、`hc.log` 里多一次 `run`）；`web press --key 'Control+KeyT'` 之后终端里出现 `input 14`（Ctrl+T = 0x14，照常发给程序；`0x17` 是 Ctrl+W）。
- `ws-tab-unsaved` → 进员工页、在档案编辑器里输入一个字（`web press` 逐键），再点终端标签页、点回员工标签页：编辑器里的字还在、`document.querySelectorAll('dialog[open]').length` 是 0。
- `ws-open-tab` → `web rightclick --selector '#instances .row[data-address="t15a"]'` → `web click --selector '#ctx-menu [data-id="open-tab"]'` → `.sheet-tab` 数量加一、新标签页里是 bob 的终端；再对同一行做一次，标签页数量不变（只切过去）。
- `ws-open-mark` → `web eval --js 'document.querySelector("#instances .row[data-address=\"t15a\"]").dataset.open'` 是 `"1"`，`.open-mark` 存在；关掉那个标签页后变成 `undefined`。
- `ws-icons` → `web eval --js 'document.querySelectorAll("#settings").length'` 是 1，父元素是 `.aside-foot .aside-acts`；点 `#aside-toggle` 收起左栏后 `#settings` 不可见（`aside[hidden]`），顶栏里没有它——再展开就回来。
- 8 格同时恢复时量 `performance.getEntriesByType("resource")` 里 `/api/instances` 的最长 `duration`（WB3 的判据：超过 500 ms 才做）。

## Gotchas

- `web open` 会整页刷新，布局从 cookie 还原；要从空工作区开始，先 `web eval` 清掉 `crew-ws-*` cookie 再刷新（旧页面在卸载前可能又写一次，清完立刻刷新）。
- 点一格里的按钮也会先聚焦这一格（`pointerdown` 捕获），所以点「×」关掉的格子就是聚焦格，焦点随后交给补位的那一格。
- 标签页是「整页 / 分屏」两类：员工页与设置各最多一个，切走不关；上 WK2 的 `dropInactivePages`（离开即关）已经删掉。
- 关标签页的确认（里面有 shell 格时先问）自 WK4 起就有了；员工页的未保存检查也还在拦关闭。
- `web drag --pos` 只认 `x,y` 像素（相对目标元素左上角）；写成 `95%,50%` 会让驱动 `die()`，接着 `web` 子命令报 `web: fetch failed`——重启驱动会丢浏览器上下文，工作区只剩 cookie 里的那份（同一上下文里刷新才会还原）。
- `.tabs`（员工页里的档案 / 记忆 / 日志 / 高级）和顶栏的标签栏 `.sheet-tabs` 不是一回事，selector 别写错；标签右端槽位永远是 `button.sheet-tab-close`（圆点与 `×` 是它里面的两个 span）。
- `ws-mock` 视觉稿对照（2026-12-01 稿子 `/home/p3g4s/crew-rs-runs/wk3-visual/`）：`web size --size 1280x800` → `header` 高 40、`.aside-head` 高 40 且两者 `bottom` 相等；`.sheet-tab` 高 26、选中那条的 `getComputedStyle(el, "::after").height` 是 `2px` 且颜色等于 `--accent`；`#new-tab` 是 26×26 且在 `.sheet-tabs` 之外；左栏底部 `.icon-btn` 26×26、`#search` 高 30；标签多于可视宽度时 `.sheet-tabs[data-over="1"]`、`mask-image` 非 `none`。再 `web size --size 760x640` 看同样几项不变（标签横向滚动、不换行）；`web click --selector '#aside-toggle'` 后 `header` 里没有 `#settings`（图标行跟着左栏一起收起），只有 `#aside-toggle`、`.brand`、标签、`#hire`。
