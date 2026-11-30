# 终端页

点左栏「在岗」的实例行（或组头的上级终端、协作图上的节点）打开 `#term/<地址>`。页面只有终端，没有顶栏（用户 2026-11-29）：实时画面（WebSocket + xterm，WebGL 渲染，拿不到就退回 DOM 渲染），终端按面板尺寸排版；打开就能在网页里键入，没有接管 / 释放这一步。终端的字体、字号、行高、字间距、字重、光标与配色在设置页「终端」一节，终端页里 Ctrl+`=` / `-` / `0` 和 Ctrl+滚轮缩放字号（PLAN §4.23，DESIGN 第 12 条）。

## Sub-features

- `term-open` 点实例行（`.inst-open`，整行都可点、Tab 可达）进 `#term/<地址>`，不再进员工档案；档案从行尾 `.inst-prof`（ⓘ，只在认得出员工时出现）进（终端页没有「档案」按钮）。组头（上级终端，通常是 Commander）点开它的终端，展开 / 收起只由行首 `.twisty`（`aria-expanded`）负责。
- `term-live` 握手成功后 `.term-stage[data-state]` 是 `live`，画面出现假 hc 的 `fake terminal`，焦点在终端里；`#main` 里没有按钮、没有 `.term-bar`，`.term-stage` 占满 `#main`。
- `term-notice` 连接正常时没有 `.term-notice`。实时画面断开而终端还在：出现「<名字> 的实时画面断开了 / 正在重新连接…」（`.term-notice.lost`，`role="status"`），重连成功后自动消失；serve 关掉：「连不上 crew serve」（`.offline`，带「重新连接」，1 s 起退避重试）；实例已退出：「<名字> 已退出」（`.exited`，`role="alert"`），画面换成它最后的快照。提示盖在终端上，`data-cols` / `data-rows` 不变。
- `term-size` 面板多大终端多大：attach 的 `cols` / `rows` 等于 `.term-host` 的 `data-cols` / `data-rows`；视口变化后发一条尺寸消息，hc 收到 RESIZE 帧；画布上没有 `transform: scale`。
- `term-renderer` `.term-host[data-renderer]` 是 `webgl`；页面拿不到 WebGL 时是 `dom`，画面照常。
- `term-links` 画面里的 OSC 8 链接悬停有下划线和手形指针、`.term-host[title]` 是「打开链接（Ctrl + 单击）」；Ctrl+单击（macOS Cmd+单击）直接 `window.open(url, "_blank", "noopener,noreferrer")`，**不弹** `confirm`；不带修饰键的单击、Meta / Shift 组合不打开；只开 http / https（`file:` 链接 xterm 不当链接）。桌面外壳把这个新窗口请求交给系统浏览器（PLAN §4.12「外部链接」）。
- `term-input` 打开就能键入：键入的字节作为通道上的 DATA 帧到 hc；Ctrl+\ 不发。
- `term-settings` 全局顶栏「设置」→ 设置页「终端」一节（`#settings/terminal` 直接跳到这一节，焦点落在「终端」标题上）；改字号 / 配色后回到终端页立刻生效、行列重算并发 RESIZE；设置存 cookie `crew-term`（只存和默认不同的项），刷新、换端口后还在；「恢复默认」清空。配色照 VS Code：勾选 `#term-theme-auto`（默认）时跟随界面明暗，分 `#term-theme-dark` / `#term-theme-light` 两个下拉框（首选暗 / 亮主题，默认 `crew-dark` / `crew-light`）；取消勾选后是一个 `#term-theme` 下拉框按主题名选。下拉框选中即生效；`.term-stage[data-theme-id]` 是实际用的主题 id（= `web/src/term/themes/` 下的文件名）。
- `term-zoom` 终端页里 Ctrl+`=`（或 Ctrl+Shift+`=`）放大、Ctrl+`-` 缩小、Ctrl+`0` 复位、Ctrl+滚轮缩放：字号每次 1、范围 6–100，行列重算（页面上不显示字号）；这些按键 `defaultPrevented`，不发给终端，整页不缩放（`devicePixelRatio`、`visualViewport.scale` 不变）。
- `term-switch` 在左栏连续切换实例：始终同一个 xterm、同一个 WebGL 上下文（切换不新建画布），换的是 WS 连接；新画面到达的那一帧替换旧画面，背景一直是主题色，`.xterm-screen` 尺寸不跳；离开终端页时 WebGL 上下文被释放（`WEBGL_lose_context`）。
- `aside-width` 左栏与主区域之间的拖动条 `.aside-handle`（`role="separator"`、`aria-orientation="vertical"`、`aria-valuenow` / `aria-valuemin` 180 / `aria-valuemax` 视口一半）：拖动改宽度，拖动中页面带 `aside-dragging` 类、不选字、终端不收鼠标事件，松手后终端只发一次尺寸；方向键 ±16 px（Shift ±64）、Home / End 到最小 / 最大、Enter 或双击回 280；宽度存 cookie `crew-aside-w`（默认宽度不存），刷新后还在；收起再展开仍是拖过的宽度；视口变窄时显示宽度被夹到视口一半，cookie 不变。
- `term-close` 离开终端页（点左栏员工或全局顶栏的入口）后 hc 收到 CLOSE。

## How to get to it (user POV)

- 网页：左栏实例行 → `#term/<地址>`；档案用行尾 ⓘ；终端设置在全局顶栏「设置」的「终端」一节；离开用左栏或全局顶栏。
- CLI：没有对应命令（网页专用）。真实终端里的效果用 `hc get <t> --json` 的 `cols` / `rows` 和 `hc read <t>` 看。

## Driving it with crew-verify

Preconditions: `launch --hc-fixture references/hc-fixtures/flow`（左栏才有实例行，`t14m` 是 alice，组头 `t12j` 是 commander）、`web start`。serve 的假 hc 记日志到 `<run>/hc.log`（NUL 分隔，一次 `connect` 在连接结束时才整段写入），attach 后先发三行：`fake terminal`、OSC 8 链接 `web link`（→ `https://example.com/crew-verify?x=1`）、OSC 8 链接 `file link`（→ `file:///etc/passwd`）；收到尺寸和输入时假 hc 也会把 `resize <hex>` / `input <hex>` 回显到画面上。

- `term-open` → `crew-verify web click --selector '#instances .row[data-address="t14m"] .inst-open'` → `location.hash` 是 `#term/t14m`；回左栏点 `#instances .row[data-address="t14m"] .inst-prof`（ⓘ）到 `#staff/alice`。组头：`crew-verify web click --selector '#instances .row.grp .inst-open'` → `#term/t12j`；点 `#instances .row.grp .twisty` 实例行消失、`aria-expanded="false"`，再点恢复。
- `term-live` → `source ./run.env; crew-verify web open --url "$URL#term/t14m"` → `crew-verify web wait --selector '.term-stage[data-state="live"]'` → `crew-verify web eval --js "[document.querySelectorAll('#main button').length, !!document.querySelector('.term-bar'), !!document.querySelector('.term-notice')]"` 是 `[0,false,false]`。
- `term-notice` → 停掉这个 run 的 serve（`kill "$SERVE_PID"`，`run.env` 里有）→ `.term-notice.offline` 出现、`data-cols` / `data-rows` 不变，`crew-verify web shot --out term/notice.png`。「断开后自动重连」（`.lost`）要在页面加载前包装 `WebSocket` 再主动关掉它，crew-verify 驱动不了，参照 2026-11-29 的 Playwright 脚本 `crew-rs-runs/term-fit/evidence-3/notice.js`（仓库外，`dropws` 一步）。
- `term-size` → `crew-verify web eval --js "(()=>{const h=document.querySelector('.term-host');return [h.dataset.cols,h.dataset.rows,getComputedStyle(document.querySelector('.xterm-screen')).transform]})()"` → 两个数字、`none`；离开页面后 `tr '\0' '\n' < hc.log | grep -m1 terminal.attach` 里的 `cols` / `rows` 与这两个数字相同，`observe` 是 `false`。
- `term-renderer` → 上面的 `data-renderer` 是 `webgl`；`crew-verify web shot --out term/live.png`。
- `term-links` → 先替换 `confirm` / `window.open` 计数（页面不刷新就一直有效）：`crew-verify web eval --js "(()=>{window.__opened=[];window.__confirms=0;const c=window.confirm;window.confirm=(m)=>{window.__confirms++;return c.call(window,m)};window.open=(...a)=>{window.__opened.push(a);return null};return 'ok'})()"`。格子大小 = `.xterm-screen` 的宽高 ÷ `data-cols` / `data-rows`（1280×800 视口下约 7×15 px），第 2 行是 `web link`、第 3 行是 `file link`。`crew-verify web hover --selector .xterm-screen --pos 20,22` → `.term-host` 的 `title` 是提示、`.xterm-screen` 的 `cursor` 是 `pointer`；`web click --selector .xterm-screen --pos 20,22`（不带修饰）和 `--mod Meta`、`--mod Control,Shift` 之后 `window.__opened` 仍是 `[]`；`--mod Control` 之后是 `[["https://example.com/crew-verify?x=1","_blank","noopener,noreferrer"]]`；对 `file link`（`--pos 20,37`）`--mod Control` 不增加；全程 `window.__confirms` 是 0、`crew-verify web console` 里没有 `dialog(confirm)`。桌面外壳真窗口（Linux）：xvfb 里起 `crew-desktop`、PATH 前面放一个记参数的假 `xdg-open`，用 XTest 按住 Ctrl 单击，参照 2026-11-30 的 `crew-rs-runs/term-links/evidence/webkitgtk-shell/`（仓库外）。
- `term-input` → `crew-verify web type --selector '.term-host' --value 'ls 中'` → `crew-verify web press --key Control+Backslash` → `crew-verify web shot --out term/typed.png`。
- `term-zoom` → `crew-verify web press --key Control+Equal`（两次）→ `data-cols` 变小 → `crew-verify web press --key Control+0` → `data-cols` 回原值；`crew-verify web eval --js 'document.cookie'` 里 `crew-term` 随之变化。
- `term-settings` → `crew-verify web click --selector '#settings'` 后点进「终端」一节（或直接 `web open --url "$URL#settings/terminal"`）；`crew-verify web shot --out term/settings.png`；改字号后点设置页的「返回」回到终端页，`data-cols` 跟着变；`crew-verify web select --selector '#term-theme-dark' --value rose-pine`（暗色界面下）后回终端页，`data-theme-id` 是 `rose-pine`；最后点 `#term-settings-reset`。
- `term-switch` → 页面开始前注入计数（`crew-verify web eval` 只能读状态，所以用 `.term-host canvas` 的数量代替）：在 `#instances .row[data-address=…] .inst-open` 之间来回点 20 次以上，每次后 `crew-verify web eval --js "document.querySelectorAll('.term-host canvas').length"` 不变、`.term-stage[data-theme-id]` 不变；要逐帧证明不闪，参照 2026-11-29 的 CDP screencast 采样脚本（`crew-rs-runs/term-fit/evidence-3/flicker/flick.js` + `anaflick.py`，在仓库外）。
- `aside-width` → `crew-verify web click --selector '.aside-handle'`（不移动的点击只给它焦点，宽度不变）→ `crew-verify web press --key Shift+ArrowRight` → `aria-valuenow` 344，`document.cookie` 含 `crew-aside-w=344` → `crew-verify web press --key Enter` → 280、cookie 清掉（`web press` 不认 `--selector`，按给有焦点的元素）。拖动过程 crew-verify 驱动不了，要测拖动参照 2026-11-29 的 Playwright 脚本 `crew-rs-runs/term-fit/evidence-3/drag.js`（仓库外）。
- `term-close` → `crew-verify web click --selector '#flow-link'`（离开终端页）→ `tr '\0' '\n' < hc.log | sed -n '/^connect$/,/__CALL__/p'` 里 attach 之后有 `input 6c7320e4b8ad`（`ls 中` 的 UTF-8），**没有** `1c`，也没有缩放键（`3d`、`2d`、`30` 单独成帧），最后一条是 `close`。

真实环境（只在任务明确授权时做）：hc 用绝对路径 `CREW_HC=$(command -v hc)`，起 serve 前 `env -u CREW_STAFF -u HC_TERMINAL_ID`；只往**自己用 `hc run --bg --name …` 起的 shell 终端**里键入。要让它出现在左栏，给它打 `hc label <t> crew=1 crew.staff=<临时 CREW_HOME 里的员工>`（`/api/instances` 只列带 `crew=1` 的终端）。看别人的终端也会改它的尺寸（DESIGN 第 12 条的代价），打开 Commander 这类终端只读查看，不按键。对照：`hc get <t> --json` 的 `cols` / `rows` 等于 `data-cols` / `data-rows`，缩放、改字体后跟着变；关掉网页后回到其它 viewer 的尺寸或默认尺寸；网页里键入的命令出现在 `hc read <t>` 里。

## Gotchas

- WebGL 渲染时画面在画布里，`web text` 读不到终端内容；判断内容用 hc.log（假 hc）或 `hc read`（真实 hc），或给页面禁掉 WebGL 改用 DOM 渲染再读 `.xterm-rows`。
- 浏览器拿不到 WebGL（无 GPU、被禁用）时 `data-renderer` 是 `dom`，这不算缺陷，但要在报告里写明测的是哪条渲染路径；2026-11-28 本机 `launch` 起的 headless Chromium 是 `webgl`。
- `web open` 不认 `--wait`（帮助里写了但没实现），等终端页用单独的 `web wait --selector '.term-stage[data-state="live"]'`。
- `web type` 用 `insertText`，一次进一段；逐键行为（Enter、方向键、Ctrl 组合、缩放键）用 `web press`。
- hc.log 里 `connect` 那一段在连接结束（点「返回」或关页面）后才落盘，读之前先离开终端页。
- 两个标签页看同一终端时最后发尺寸的说了算；两边都能键入，按到达顺序交错。
- 终端设置存 cookie，验证前后都点一次「恢复默认」，免得上一轮的字号影响 `data-cols` 的期望值；左栏宽度同理（对拖动条按 Enter 复位），否则 `data-cols` 也会差。
