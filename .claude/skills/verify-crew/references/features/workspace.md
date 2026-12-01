# 工作区（分屏）

主区是一个工作区（PLAN §4.26，DESIGN 第 28 条）：分屏标签页里的每个格子放一个终端或协作图，每格上方有一条标题栏；员工页、设置是整页（WK2 还没有标签栏，离开就关）。工作区为准，地址栏是聚焦内容的镜像；布局存 cookie `crew-ws-<项目根的 FNV-1a>`，刷新后还原。

## Sub-features

- `ws-split` 左栏实例行 / 组头右键「向右分屏打开」「向下分屏打开」（`#ctx-menu [data-id="split-right"|"split-down"]`）：聚焦的格子一分为二，新格子在右 / 下、拿到焦点；已经开着的终端只切过去不再拆（同一终端全工作区只开一次）；一页最多 8 格，满了就换掉聚焦的格子。
- `ws-layout` 每格按模型算出的矩形绝对定位（`.split-pane`，平铺）；`data-cols` / `data-rows` 与各自 `.term-host` 的像素尺寸一致；拆分后原来的格子不重连（`.term-stage[data-state]` 一直 `live`，假 hc 回显的是一条 `resize`）。
- `ws-focus` 点一格 = 聚焦它（`data-focused="true"`，地址栏跟着变成 `#term/<地址>`）；键入只进聚焦的格子。
- `ws-title` 标题栏 `.pane-title[data-pane]`：名字（title 为主名，地址在悬浮提示）· cwd · 状态图标 · `button[data-split="right"|"down"]`（WK4 新开 shell 之前，在新格子里打开协作图）· `button[data-closes="detach"]`「×」。右键标题栏：「向右 / 向下分屏打开协作图」（`flow-right` / `flow-down`）、终端的「退出」（`stop`，不确认，和左栏同一个动作）、「关闭面板」（`close`）。
- `ws-close` 「×」、右键「关闭面板」、Ctrl+Shift+W 关闭聚焦的格子：查看格只断开（hc 那边终端照常运行，`hc.log` 里没有 `kill`），兄弟补位、焦点给补位的那一格；Ctrl+W 照常发给程序（`input 17`）。
- `ws-end` 标题栏右键「退出」：同一帧移除这一格，`hc.log` 有 `kill <地址> --json`，没有确认框、没有 toast。
- `ws-divider` 分隔条 `.pane-divider[data-dir="r"|"c"]`（`role="separator"`、`aria-valuenow` 百分比）：拖动改比例，松手写 cookie；双击回一半；方向键、Home / End / Enter 见 `PLAN §4.26`。
- `ws-park` 去员工页 / 设置：分屏标签页 `hidden`，里面的终端停放（`.term-stage[data-state="idle"]`，`hc.log` 里那条连接 `close`）；回来重新 `live`。
- `ws-restore` 刷新后布局、比例、焦点都还原；cookie 里的地址不在了但同名终端在（`crew revive` 接回）→ 换成新地址；都对不上 → 格子显示「这个终端已经不在了」+「关闭面板」，不握手。

## Driving it with crew-verify

Preconditions: `launch --hc-fixture references/hc-fixtures/flow`、`web start`。实测参照 2026-11-30 的证据 `crew-rs-runs/2026-11-30-senior-fe-wk2/evidence/logs/split-*.log`（仓库外）。

- `ws-split` → 点 `#instances .row[data-address="t14m"] .inst-open` → `web rightclick --selector '#instances .row[data-address="t15a"]'` → `web click --selector '#ctx-menu [data-id="split-right"]'` → 再对 `t16b` 选 `split-down` → `web eval` 读每个 `.split-pane` 的 `getBoundingClientRect()`、`.term-host` 的 `data-cols` / `data-rows` 与 `.term-stage[data-state]`（三格都 `live`）。
- `ws-close` → `web click --selector '.split-pane[data-pane="p3"] button[data-closes]'`；Ctrl+Shift+W：先点一格的 `.term-host` 再 `web press --key Control+Shift+KeyW`；`tr '\0' '\n' < hc.log | grep -c '^kill$'` 不变。
- `ws-divider` → `web drag --from '.pane-divider[data-dir="r"]' --to '<另一格的 .term-host>' --pos 280,300`，之后 `aria-valuenow` 变了、cookie `crew-ws-*` 里根节点的 `r` 跟着变；`web open --url "$URL"` 刷新后 `aria-valuenow` 不变。
- `ws-restore` → 用 `web eval` 写一个 cookie（`{"v":1,"active":"s1","mru":["s1"],"sheets":[{"id":"s1","f":"p2","n":{"d":"r","r":0.5,"a":{"id":"p2","c":"t","addr":"t99x","name":"alice-crew-rs"},"b":{"id":"p3","c":"t","addr":"t98y","name":"ghost"}}}]}`，名字 `crew-ws-` + 项目根的 FNV-1a）再刷新：`p2` 变成 `term:t14m` 且 `live`，`p3` 有 `.term-notice.gone`，`hc.log` 里没有 `t98y`。
- 8 格同时恢复时量 `performance.getEntriesByType("resource")` 里 `/api/instances` 的最长 `duration`（WB3 的判据：超过 500 ms 才做）。

## Gotchas

- `web open` 会整页刷新，布局从 cookie 还原；要从空工作区开始，先 `web eval` 清掉 `crew-ws-*` cookie 再刷新（旧页面在卸载前可能又写一次，清完立刻刷新）。
- 点一格里的按钮也会先聚焦这一格（`pointerdown` 捕获），所以点「×」关掉的格子就是聚焦格，焦点随后交给补位的那一格。
- WK2 没有标签栏：员工页、设置离开就关，Ctrl+Tab 等随 WK3。
