# 协作图

顶栏「协作图」打开 `#flow`：把在岗的 crew 实例按 hc 的父子关系画成图（谁派给谁），状态用字形 + 颜色标出，每个 working 员工到它的根的那条路径高亮；图下方是一条停靠栏，分「活动」「其他终端」两页（其他终端 = 挂在节点下、但不是 crew 实例的终端，非 crew 启动的 agent 排在最前面并带 `▲`），默认收起成一行；表头右侧「全屏」让图铺满屏幕。数据来自 `/api/flow/graph`（3 秒轮询）和 `/api/flow/activity`（5 秒，FL2；还没合并时是 404，页面显示「消息连线未启用」）。只在协作图页、并且页面可见时轮询。

## Sub-features

- `flow-entry` 顶栏 `#flow-link` → `#flow`；直接打开 `…/#flow` 也能到。离开前同样过「未保存」检查。
- `flow-tree` 树布局（默认）：父在左、子在右，父节点纵向居于第一个和最后一个子节点之间。
- `flow-stages` 阶段布局：按队分泳道；没有消息连线时每队成员排成一列。选择存在 `localStorage["crew.flow.layout"]`，刷新后保留。
- `flow-status` 节点的 `data-status` 是归一后的 `working|idle|blocked|done`；hc 的其他取值（如 `starting`）和 `null` 都按 idle 画，原值在悬停提示里。
- `flow-lit` 每个 working 节点到根的整条路径：节点带 `.lit`，边带 `.edge.lit`。
- `flow-open-staff` 员工节点（`data-staff`）可点、可 Tab 聚焦后回车，跳 `#staff/<员工名>`；组头（`kind=root`）不可点。
- `flow-dock` 停靠栏 `.flow-dock`：默认收起，只露一行——两个页签 `.dock-tab[data-tab="log"|"others"]` 带计数（有 `agent_not_crew` 时「其他终端」页签带 `▲ n`），右侧是最新一条活动和 `.dock-toggle`（`aria-expanded`）。点页签 = 选中并展开，再点当前页签或「收起」= 收起。展开与否、当前页存在 `localStorage["crew.flow.dock.open"]`（`"1"` 展开）和 `["crew.flow.dock.tab"]`，刷新后保留。`#flow-log`、`#flow-others` 一直在 DOM 里，不在当前页或收起时带 `hidden`：数 `.entry` / `.row` 不受影响，但读文字要用 `textContent`（`innerText` 是空的）或先展开。
- `flow-fullscreen` `#flow-fullscreen`（`aria-label`「全屏」/「退出全屏」，`aria-pressed`）：支持 Fullscreen API 时 `#flow` 成为 `document.fullscreenElement`、类 `body full api`；不支持（`document.fullscreenEnabled` 为 false 或请求被拒）时退到视口内铺满，类 `body full fallback`。两种都盖住顶栏和左栏、图占满剩余高度并重新适配视图（不放大超过 1 倍，放得下就居中）、滚轮可缩放；Esc 或再点按钮退出，退出后回到原视图。不用 Tauri 窗口 API。
- `flow-others` `#flow-others .row[data-kind]`：`agent_not_crew` 在前，再按地址；已结束的终端不出现；`hc ls --all` 失败时显示「暂时未知」。
- `flow-activity-off` activity 404：不画消息连线和日志，图下方「消息连线未启用」，本次进页面不再请求 activity。
- `flow-error` `/api/flow/graph` 失败：第一次就失败显示「读取协作图失败」；之后失败保留上一次的图，顶部 `role=alert`「刷新协作图失败，显示的是上一次的数据」。
- `flow-empty` 没有 crew 实例：「没有在岗的 crew 实例。…」。

## How to get to it (user POV)

- 网页：顶栏「协作图」按钮；地址栏 `#flow`。
- 没有 CLI 入口；同一份 hc 数据的另一视角是网页左栏的「在岗」实例树（`/api/instances`）。

## Driving it with crew-verify

Preconditions:

- 用夹具起 run：`crew-verify launch --run-dir $(mktemp -d /tmp/cvf.XXXX) --evidence <仓库外> --hc-fixture .claude/skills/verify-crew/references/hc-fixtures/flow`（夹具内容与期望图见该目录的 `README.md`）。不给 `--hc-fixture` 时假 hc 报不出任何终端，协作图只有空状态。
- `crew-verify doctor` 全绿；`crew-verify web start`。

- **接口。** `curl -s -H "X-Crew-Token: $TOKEN" "http://127.0.0.1:$PORT/api/flow/graph"`（`run.env` 里有 `PORT`/`TOKEN`）→ 6 个节点（t12j 根 + t14m…t18d），`others` 是 `t20a terminal`、`t21b agent_not_crew`；`t18d` 的 `status` 是原样的 `"starting"`。
- **打开。** `crew-verify web click --selector '#flow-link'`，等 3 秒。`location.hash` 是 `#flow`；`#flow .node[data-address]` 6 个；`.node.lit` 是 `t12j`、`t14m`；`.edge.lit` 只有 `t12j→t14m`；`t18d` 的 `data-status` 是 `idle`；`#flow-layout button[aria-pressed=true]` 是 `tree`。
- **其他终端。** `[...document.querySelectorAll('#flow-others .row[data-kind]')].map(r => [r.dataset.address, r.dataset.kind])` → `[["t21b","agent_not_crew"],["t20a","terminal"]]`。
- **activity 未启用。** FL2 合并前：`.flow-messages` 文本 `消息连线未启用`，`#flow-log .entry` 为 0。
- **阶段布局。** `crew-verify web click --selector '#flow-layout button[data-layout="stages"]'` → 节点 `transform` 变化、`localStorage.getItem("crew.flow.layout")` 是 `"stages"`；`crew-verify web open --url "<URL 去掉 ?token=…>#flow"` 后 `aria-pressed=true` 仍是 `stages`。用完点回 `tree`。
- **跳员工（键盘）。** `crew-verify web eval --js 'document.querySelector("#flow .node[data-staff=\"alice\"]").focus()'`，`crew-verify web press --key Enter` → `#staff/alice`，`h1` 是 `alice · 验证样例员工`。
- **跳员工（鼠标）。** `crew-verify web click --selector '#flow .node[data-address="t15a"]'` → `#staff/bob`。点组头 `t12j` 不跳。
- **消息线：悬停才画，三态开关记在 localStorage。** 夹具本身没有消息，先给 `/api/flow/activity` 注入 5 条（`window.fetch` 补丁，返回 `{ generated_ms, sessions: [], activity: [], edges: [...] }`，`edges` 形如 `{ from: "t12j", to: "t14m", count: 3, last_ms: now - 20000, seen_by: "sender" }`）。默认是 `hover`：`crew-verify web hover --selector '#flow .node[data-staff="alice"]'` → `#flow path.edge.msg` 4 条（与 alice 相连的），其余消息不画；鼠标移开后 300 ms 内仍保留，方便移到胶囊上读提示。点 `#flow-msg-mode button[data-mode="off"]` → 消息线 0 条、`#flow-msg-list li[data-from][data-to]` 5 条，`localStorage["crew.flow.messages"]` 是 `"off"`，`aria-pressed` 只在 `off` 上是 `true`。点 `"all"` → 5 条消息线全画。`web open` 整页导航后选择仍是 `all`（记住选择）；用完点回 `hover`。
- **主题。** `crew-verify web click --name '亮色'` 截一张，再 `--name '暗色'` 点回。
- **刷新失败。** 先 `web open` 到 `#flow`，再 `web eval` 把 `window.fetch` 换成对 `/api/flow/graph` 回 502 `{error, hint}`；4 秒后 `#flow [role=alert]` 是「刷新协作图失败，显示的是上一次的数据：…（提示：…）」，节点仍是 6 个。
- **空状态。** 同样把 `/api/flow/graph` 换成 `{generated_ms, nodes: [], others: []}` → `.flow-graph` 文本「没有在岗的 crew 实例。…」，`#flow-others` 的 `textContent`「没有挂在节点下的其他终端。」（收起时 `hidden`）。
- **停靠栏。** 打开后 `.flow-dock .dock-toggle` 的 `aria-expanded` 是 `"false"`、`#flow-log` 带 `hidden`；`crew-verify web click --selector '.flow-dock .dock-tab[data-tab="others"]'` → 展开、`#flow-others` 不再 `hidden`、`localStorage["crew.flow.dock.open"]` 是 `"1"`、`["crew.flow.dock.tab"]` 是 `"others"`；`web open` 整页导航后仍展开在「其他终端」。用完点 `.dock-toggle` 收起。
- **全屏。** `crew-verify web click --selector '#flow-fullscreen'` → `document.fullscreenElement.id` 是 `flow`、`#flow` 类含 `full api`、`.flow-rf` 高度接近视口；`crew-verify web eval --js 'document.exitFullscreen()'`（headless 里 Esc 不由浏览器界面处理）→ 类回到 `body`。退路：先 `eval` `Object.defineProperty(Document.prototype, "fullscreenEnabled", {get: () => false, configurable: true})`，再点按钮 → 类 `body full fallback`、`header` 被盖住；`crew-verify web press --key Escape` → 退出，焦点回到 `#flow-fullscreen`。键盘：聚焦 `#flow-msg-mode` 最后一个按钮后 Tab 落在 `#flow-fullscreen`。
- **轮询。** 包一层 `window.fetch` 计数：可见时 7 秒内 `/api/flow/graph` ≥ 2 次；`Object.defineProperty(document, "visibilityState", {get: () => "hidden"})` 并派发 `visibilitychange` 后 7 秒内 0 次；离开 `#flow`（点左栏员工）后 0 次。
- **证据。** `web shot --out flow/tree-dark.png`、`flow/stages-dark.png`、`flow/tree-light.png`、`flow/node-to-staff.png`、`flow/error.png`、`flow/empty.png`、`flow/dock-open.png`、`flow/fullscreen.png`。console 证据单独起一个 run，只做「打开 → 切布局 → 点节点」后 `web console`：FL2 合并前应只有一条 `/api/flow/activity` 404。

## Gotchas

- 夹具文件是多行 JSON，`crew-verify` 会压成一行再交给假 hc（crew 只读 hc 输出的最后一行）；手工 `FAKE_HC_LS_REPLY=` 时也要一行。
- 节点是 React Flow 自绘的 `div.node`：点它本身（默认点中心）就行，不用再指定文字；`root` 组头的文字也在这个 div 里，点击不会跳转。
- 视觉层（`web/src/flow/view/*`）由 ui-designer 维护；改了以后以这里的句柄为准，句柄要保留：`#flow`、`.node[data-address]`（员工另带 `data-staff`、`data-status`）、`.node.lit`、`.edge[data-from][data-to]`、`#flow-layout button[data-layout]`、`#flow-msg-mode button[data-mode]`、`#flow-msg-list`、`#flow-log .entry`、`#flow-others .row[data-kind]`、`.flow-dock .dock-tab[data-tab]`、`.flow-dock .dock-toggle`、`#flow-fullscreen`。
- `web open --url` 是整页导航，之前 `eval` 装的 `window.fetch` 补丁会丢：先 open 再补丁。
- 左栏的 `/api/instances` 轮询不看页面是否可见（App 原有行为），数轮询时只数 `/api/flow/*`。
