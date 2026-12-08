# 协作图

顶栏「协作图」打开 `#flow`：把在岗的 crew 实例按 hc 的父子关系画成图（谁派给谁），状态用图标 + 颜色标出，每个 working 员工到它的根的那条路径高亮；图下方是一条停靠栏「其他终端」（挂在节点下、但不是 crew 实例的终端；非 crew 启动的 agent 排在最前面并带警告图标（`svg`）），默认收起成一行；表头右侧「全屏」把图铺满页面（页面内 fixed 铺满视口，不走浏览器 Fullscreen API）。数据只来自 `/api/flow/graph`（3 秒轮询），不读 agent 的会话文件（PLAN §4.17 已删除）。只在协作图页、并且页面可见时轮询。

## Sub-features

- `flow-entry` 左栏底部的 `#flow-link`（WK3 起从顶栏挪下来；左栏收起时先展开）→ `#flow`；直接打开 `…/#flow` 也能到。离开员工页时同样过「未保存」检查。WK2 起协作图是分屏内容（用户 2026-11-30 Q2=B）：在聚焦的格子里打开（`.split-pane[data-content="flow"]`，标题栏名字「协作图」），也可以从终端标题栏右键「向右 / 向下分屏打开协作图」与终端并排（见 `workspace.md`）。
- `flow-tree` 树布局（默认）：父在左、子在右，父节点纵向居于第一个和最后一个子节点之间。
- `flow-stages` 阶段布局：按队分泳道，每队成员排成一列。选择存在 `localStorage["crew.flow.layout"]`，刷新后保留。
- `flow-status` 节点的 `data-status` 是归一后的 `working|idle|blocked|done`；hc 的其他取值（如 `starting`）和 `null` 都按 idle 画，原值在悬停提示里。
- `flow-lit` 每个 working 节点到根的整条路径：节点带 `.lit`，边带 `.edge.lit`。
- `flow-open-terminal` 在场的节点（员工节点和组头 `kind=root`，即上级终端）可点、可 Tab 聚焦后回车，跳 `#term/<地址>`（用户 2026-11-28：点实例直接开终端）；`aria-label` 是「打开 <名字> 的终端（<状态>）」。员工档案从左栏「员工」一节进（终端页没有顶栏；实例行尾的 ⓘ 已在 2026-11-30 去掉）。
- `flow-node-menu` 右键（或 Tab 到节点后按菜单键 / Shift+F10）弹的是左栏同一个菜单（用户 2026-11-30 追加）：员工节点「打开档案」+「退出」，根节点（Commander）只有「退出」，已经不在的节点（`.node.gone`）不能结束、也不出「退出」；点空白处不弹。菜单本体是 `#ctx-menu`，`FlowCanvas` 只把节点和坐标交给页面的 `onMenu`，菜单数据与接口调用在 `FlowPage`（`web/src/rowActions.ts` 的 `rowMenuItems`）。退出是**乐观**的（用户 2026-11-30）：点下去的同一帧节点（含子树里的节点、连到它们的边）就从图上消失，不等 kill 的响应；之后仍列着这些地址的轮询响应也不画（`App` 的「正在结束」集合，`web/src/shell/pendingEnd.ts`），要等 `/api/flow/graph` 和 `/api/instances` 都不再列出它们才移除，所以假 hc 的静态夹具下节点会**一直保持隐藏**——这是预期行为（真实 hc 下节点变成 `gone` 或消失）。失败时从集合里移除，节点恢复并弹常驻错误 toast。成功（kill 返回）后协作图立刻重读一次 `/api/flow/graph`（`useFlow` 的 `refresh`，不等 3 秒轮询）；如果这时开着被结束（含被根节点连带结束）的终端页，直接回主区空状态，见 `terminal.md` 的 `inst-stop`。
- `flow-nameless` 夹具 `t23e` 模拟前台 `crew run`（PLAN §4.8）：hc 里没有终端名，只有 `crew.staff: bob`。接口里它的 `name` 是 `null`、`staff` 是 `bob`、`title` 是 `lint 样例员工`，有终端名的 `t12j` 的 `staff` 仍是 `null`；图上这个节点第一行是 `lint 样例员工`，不是「（未命名）」，地址只在悬浮提示里。
- `flow-dock` 停靠栏 `.flow-dock`：默认收起，只露一行——标题 `#flow-dock-others`「其他终端」带计数（有 `agent_not_crew` 时带警告图标 + `n`，图标是 lucide 的 `svg`），右侧是 `.dock-toggle`（`aria-expanded`、「展开」/「收起」）。展开与否存在 `localStorage["crew.flow.dock.open"]`（`"1"` 展开），刷新后保留。`#flow-others` 一直在 DOM 里，收起时带 `hidden`：数 `.row` 不受影响，但读文字要用 `textContent`（`innerText` 是空的）或先展开。
- `flow-fullscreen` `#flow-fullscreen`（`aria-label`「全屏」/「退出全屏」，`aria-pressed`）：点开时 `#flow` 类 `body full`（fixed 铺满视口，盖住顶栏和左栏），`document.fullscreenElement` 始终为 `null`——不走 Fullscreen API，也不用 Tauri 窗口 API。图占满剩余高度并重新适配视图（不放大超过 1 倍，放得下就居中）、滚轮可缩放；Esc 或再点按钮退出，退出后回到原视图。
- `flow-others` `#flow-others .row[data-kind]`：`agent_not_crew` 在前，再按地址；已结束的终端不出现；`hc ls --all` 失败时显示「暂时未知」。
- `flow-error` `/api/flow/graph` 失败：第一次就失败显示「读取协作图失败」；之后失败保留上一次的图，顶部 `role=alert`「刷新协作图失败，显示的是上一次的数据」。
- `flow-empty` 没有 crew 实例：「没有在岗的 crew 实例。…」。

## How to get to it (user POV)

- 网页：左栏底部的「协作图」图标；地址栏 `#flow`。
- 没有 CLI 入口；同一份 hc 数据的另一视角是网页左栏的「在岗」实例树（`/api/instances`）。

## Driving it with crew-verify

Preconditions:

- 用夹具起 run：`crew-verify launch --run-dir $(mktemp -d /tmp/cvf.XXXX) --evidence <仓库外> --hc-fixture .claude/skills/verify-crew/references/hc-fixtures/flow`（夹具内容与期望图见该目录的 `README.md`）。不给 `--hc-fixture` 时假 hc 报不出任何终端，协作图只有空状态。
- `crew-verify doctor` 全绿；`crew-verify web start`。

- **接口。** `curl -s -H "X-Crew-Token: $TOKEN" "http://127.0.0.1:$PORT/api/flow/graph"`（`run.env` 里有 `PORT`/`TOKEN`）→ 7 个节点（t12j 根 + t14m…t18d + 没有终端名的 t23e），`others` 是 `t20a terminal`、`t21b agent_not_crew`；`t18d` 的 `status` 是原样的 `"starting"`。
- **打开。** `crew-verify web click --selector '#flow-link'`，等 3 秒。`location.hash` 是 `#flow`；`#flow .node[data-address]` 7 个；`.node.lit` 是 `t12j`、`t14m`；`.edge.lit` 只有 `t12j→t14m`；`t18d` 的 `data-status` 是 `idle`；`#flow-layout button[aria-pressed=true]` 是 `tree`。
- **其他终端。** `[...document.querySelectorAll('#flow-others .row[data-kind]')].map(r => [r.dataset.address, r.dataset.kind])` → `[["t21b","agent_not_crew"],["t20a","terminal"]]`。
- **不再有活动日志与消息线。** 页面里没有 `#flow-msg-mode`、`#flow-log`、`#flow-msg-list`；`window.fetch` 里不出现 `/api/flow/activity`。
- **阶段布局。** `crew-verify web click --selector '#flow-layout button[data-layout="stages"]'` → 节点 `transform` 变化、`localStorage.getItem("crew.flow.layout")` 是 `"stages"`；`crew-verify web open --url "<URL 去掉 ?token=…>#flow"` 后 `aria-pressed=true` 仍是 `stages`。用完点回 `tree`。
- **开终端（键盘）。** `crew-verify web eval --js 'document.querySelector("#flow .node[data-staff=\"alice\"]").focus()'`，`crew-verify web press --key Enter` → `#term/t14m`；左栏 `#staff .row[data-name="alice"]` 到 `#staff/alice`（实例行尾的 ⓘ 已在 2026-11-30 去掉）。
- **开终端（鼠标）。** `crew-verify web click --selector '#flow .node[data-address="t15a"]'` → `#term/t15a`；点组头 `t12j` → `#term/t12j`（上级终端没有员工，它那一行也不再有档案入口）。
- **右键菜单（员工节点）。** `crew-verify web rightclick --selector '#flow .node[data-staff="alice"]'` → `crew-verify web aria --selector '#ctx-menu'` 是 `menu "<名字> 的操作": menuitem "打开档案", menuitem "退出"`；点 `[data-id="profile"]` → `#staff/alice`。根节点 `#flow .node[data-address="t12j"]` 右键后菜单里只有「退出」。菜单开着时右键另一个节点，`#ctx-menu` 仍然只有 1 个、`aria-label` 换成新节点的名字。
- **右键菜单（退出）。** `web rightclick --selector '#flow .node[data-staff="bob"]'` → `web click --selector '#ctx-menu [data-id="stop"]'` → `document.querySelectorAll('dialog[open]').length` 是 0、`document.querySelector('#toast').hidden` 是 `true`（也不弹成功提示），`tr '\0' '\n' < "$RUN_DIR/hc.log" | grep -A2 -m1 '^kill$'` 是 `kill` / `t15a` / `--json`；点完这一帧 `#flow .node[data-staff="bob"]` 就不在 `document.querySelectorAll('#flow .node')` 里了（同一帧隐藏，不等接口）；等 4 秒后仍然不在（静态夹具下靠「正在结束」集合隐藏，预期行为）。协作图在成功后**立刻**重读一次 `/api/flow/graph`（`useFlow` 的 `refresh`；数 `/api/flow/graph` 的 fetch 计数，不必等 3 秒）。从根节点退出会连带结束整棵子树（夹具下 6 个实例），也不弹确认。键盘：`web eval --js 'document.querySelector("#flow .node[data-staff=\"carol\"]").focus()'` → `web press --key 'Shift+F10'` → 焦点在 `[data-id="stop"]` → Enter，`hc.log` 出现 `kill` / `t16b` / `--json`。
- **主题。** `crew-verify web click --name '亮色'` 截一张，再 `--name '暗色'` 点回。
- **刷新失败。** 先 `web open` 到 `#flow`，再 `web eval` 把 `window.fetch` 换成对 `/api/flow/graph` 回 502 `{error, hint}`；4 秒后 `#flow [role=alert]` 是「刷新协作图失败，显示的是上一次的数据：…（提示：…）」，节点仍是 6 个。
- **空状态。** 同样把 `/api/flow/graph` 换成 `{generated_ms, nodes: [], others: []}` → `.flow-graph` 文本「没有在岗的 crew 实例。…」，`#flow-others` 的 `textContent`「没有挂在节点下的其他终端。」（收起时 `hidden`）。
- **停靠栏。** 打开后 `.flow-dock .dock-toggle` 的 `aria-expanded` 是 `"false"`、`#flow-others` 带 `hidden`；`crew-verify web click --selector '.flow-dock .dock-toggle'` → 展开、`#flow-others` 不再 `hidden`、`localStorage["crew.flow.dock.open"]` 是 `"1"`；`web open` 整页导航后仍展开。用完再点一次 `.dock-toggle` 收起。
- **全屏。** `crew-verify web click --selector '#flow-fullscreen'` → `document.fullscreenElement` 仍为 `null`、`#flow` 类含 `full`、`.flow-rf` 高度接近视口、`header` 被盖住；`crew-verify web press --key Escape` → 类回到 `body`，焦点仍在 `#flow-fullscreen`（点击后焦点没动过）。键盘：聚焦 `#flow-layout` 最后一个按钮后 Tab 落在 `#flow-fullscreen`。
- **署名角标。** 画布右下角没有 xyflow 的「React Flow」链接（用户 2026-11-30 要求隐藏）：`crew-verify web eval --js '(()=>[document.querySelectorAll(".react-flow__attribution").length, document.querySelector("#flow").textContent.includes("React Flow")])()'` → `[0, false]`；全屏下再查一次同上。许可证说明仍在 `web/LICENSES.txt`（`make web` 生成，`grep -c xyflow web/LICENSES.txt` 不为 0），隐藏角标不影响 MIT 要求。
- **轮询。** 包一层 `window.fetch` 计数：可见时 7 秒内 `/api/flow/graph` ≥ 2 次；`Object.defineProperty(document, "visibilityState", {get: () => "hidden"})` 并派发 `visibilitychange` 后 7 秒内 0 次；离开 `#flow`（点左栏员工）后 0 次。
- **证据。** `web shot --out flow/tree-dark.png`、`flow/stages-dark.png`、`flow/tree-light.png`、`flow/node-to-staff.png`、`flow/error.png`、`flow/empty.png`、`flow/dock-open.png`、`flow/fullscreen.png`。console 证据单独起一个 run，只做「打开 → 切布局 → 点节点」后 `web console` 应为空。

## Gotchas

- 夹具文件是多行 JSON，`crew-verify` 会压成一行再交给假 hc（crew 只读 hc 输出的最后一行）；手工 `FAKE_HC_LS_REPLY=` 时也要一行。
- 节点是 React Flow 自绘的 `div.node`：点它本身（默认点中心）就行，不用再指定文字；`root` 组头的文字也在这个 div 里，点它开的是上级终端。
- 视觉层（`web/src/flow/view/*`）由 ui-designer 维护；改了以后以这里的句柄为准，句柄要保留：`#flow`、`.node[data-address]`（员工另带 `data-staff`、`data-status`）、`.node.lit`、`.edge[data-from][data-to]`、`#flow-layout button[data-layout]`、`#flow-others .row[data-kind]`、`.flow-dock .dock-toggle`、`#flow-fullscreen`。
- `web open --url` 是整页导航，之前 `eval` 装的 `window.fetch` 补丁会丢：先 open 再补丁。
- 左栏的 `/api/instances` 轮询不看页面是否可见（App 原有行为），数轮询时只数 `/api/flow/*`。
