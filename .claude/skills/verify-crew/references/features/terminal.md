# 终端页

在岗实例行的「▤」打开 `#term/<地址>`：实时画面（WebSocket + xterm，WebGL 渲染，拿不到就退回 DOM 渲染），终端按面板尺寸排版；点「接管输入」后在网页里键入会发进终端，点「释放输入」或按 Ctrl+\ 回到只看（PLAN §4.23，DESIGN 第 12 条）。

## Sub-features

- `term-live` 握手成功后顶栏状态是「实时」，画面出现假 hc 的 `fake terminal`。
- `term-size` 面板多大终端多大：attach 的 `cols` / `rows` 等于 `.term-host` 的 `data-cols` / `data-rows`；视口变化后发一条尺寸消息，hc 收到 RESIZE 帧；画布上没有 `transform: scale`。
- `term-renderer` `.term-host[data-renderer]` 是 `webgl`；页面拿不到 WebGL 时是 `dom`，画面照常。
- `term-claim` 默认只看：没接管时键入不到 hc；点「接管输入」后按钮变「释放输入」（`aria-pressed="true"`）、画面描一圈强调色，键入的字节作为通道上的 DATA 帧到 hc；Ctrl+\ 释放，且不会发到 hc。
- `term-close` 离开终端页（点「返回」）后 hc 收到 CLOSE。

## How to get to it (user POV)

- 网页：左栏在岗实例行的「▤」→ `#term/<地址>`；顶栏「接管输入」/「释放输入」、「返回」。
- CLI：没有对应命令（网页专用）。真实终端里的效果用 `hc get <t> --json` 的 `cols` / `rows` 和 `hc read <t>` 看。

## Driving it with crew-verify

Preconditions: `launch --hc-fixture references/hc-fixtures/flow`（左栏才有实例行，地址如 `t14m`）、`web start`。serve 的假 hc 记日志到 `<run>/hc.log`（NUL 分隔，一次 `connect` 在连接结束时才整段写入），attach 后先发一行 `fake terminal`；收到尺寸和输入时假 hc 也会把 `resize <hex>` / `input <hex>` 回显到画面上。

- `term-live` → `source ./run.env; crew-verify web open --url "$URL#term/t14m"` → `crew-verify web wait --selector '.term-state.live'` → `crew-verify web text --selector '.term-bar'` 含「实时」与「接管输入」。
- `term-size` → `crew-verify web eval --js "(()=>{const h=document.querySelector('.term-host');return [h.dataset.cols,h.dataset.rows,getComputedStyle(document.querySelector('.xterm-screen')).transform]})()"` → 两个数字、`none`；离开页面后 `tr '\0' '\n' < hc.log | grep -m1 terminal.attach` 里的 `cols` / `rows` 与这两个数字相同，`observe` 是 `false`。
- `term-renderer` → 上面的 `data-renderer` 是 `webgl`；`crew-verify web shot --out term/live.png`。
- `term-claim` → `crew-verify web type --selector '.term-host' --value nope`（没接管）→ `crew-verify web click --name '接管输入' --exact` → `crew-verify web eval --js "document.querySelector('.term-bar button').getAttribute('aria-pressed')"` 是 `"true"` → `crew-verify web type --selector '.term-host' --value 'ls 中'` → `crew-verify web press --key Control+Backslash` → 按钮回到「接管输入」→ `crew-verify web shot --out term/claimed.png`（在释放前截）。
- `term-close` → `crew-verify web click --name '返回' --exact` → `tr '\0' '\n' < hc.log | sed -n '/^connect$/,/__CALL__/p'` 里 attach 之后有 `input 6c7320e4b8ad`（`ls 中` 的 UTF-8），**没有** `6e6f7065`（`nope`）也没有 `1c`，最后一条是 `close`。

真实环境（只在任务明确授权时做）：hc 用绝对路径 `CREW_HC=$(command -v hc)`，起 serve 前 `env -u CREW_STAFF -u HC_TERMINAL_ID`；只对**自己用 `hc run --bg --name …` 起的 shell 终端**接管输入，看别人的终端也会改它的尺寸（DESIGN 第 12 条的代价）。对照：`hc get <t> --json` 的 `cols` / `rows` 等于 `data-cols` / `data-rows`；关掉网页后回到其它 viewer 的尺寸或默认尺寸；网页里键入的命令出现在 `hc read <t>` 里。

## Gotchas

- WebGL 渲染时画面在画布里，`web text` 读不到终端内容；判断内容用 hc.log（假 hc）或 `hc read`（真实 hc），或给页面禁掉 WebGL 改用 DOM 渲染再读 `.xterm-rows`。
- 浏览器拿不到 WebGL（无 GPU、被禁用）时 `data-renderer` 是 `dom`，这不算缺陷，但要在报告里写明测的是哪条渲染路径；2026-11-28 本机 `launch` 起的 headless Chromium 是 `webgl`。
- `web open` 不认 `--wait`（帮助里写了但没实现），等终端页用单独的 `web wait --selector '.term-state.live'`。
- `web type` 用 `insertText`，一次进一段；逐键行为（Enter、方向键、Ctrl 组合）用 `web press`。
- hc.log 里 `connect` 那一段在连接结束（点「返回」或关页面）后才落盘，读之前先离开终端页。
- 两个标签页看同一终端时最后发尺寸的说了算；都接管时都能键入（不互斥），按到达顺序交错。
