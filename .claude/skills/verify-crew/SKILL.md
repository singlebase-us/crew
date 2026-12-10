---
name: verify-crew
description: 验证 crew-rs（命令 crew）——coding agent 团队编排器，主界面是 CLI，另有 crew app（Agentic IDE，desktop/ 的 Tauri 外壳 + web/ 页面，经 crew serve --stdio 与后台说话）。用于需要像用户一样真正跑起来验证某个功能（招聘、记忆、lint、网页与 CLI 行为一致）时；skill 附带 crew-verify 启动器与 Playwright 网页驱动，产物只写仓库外。
version: 1.21.3
---

# 验证 crew-rs

crew 是 coding agent 团队编排器（终端交给 herdr 的 `hc` 跑）：员工档案在 `~/.crew/staff/<name>/`，CLI 做招聘、派活、汇报树、验收、记忆、lint；crew app 是它的 Agentic IDE（`desktop/` 的 Tauri 外壳 + `web/` 页面，经 `crew serve --stdio` 和后台说话，HTTP 的 `crew serve` 只给测试替身和调试用）。这份 skill 教你**真的把 crew 跑起来、像用户那样操作一个功能、留下别人能复核的证据**，而不是读代码猜行为。

两条主线：

- **CLI**（cargo 的 target 目录下 `debug/crew …`）是主要 surface，也是唯一能覆盖全部功能的地方。
- **crew app 的网页**是第二个 surface，功能与 CLI 一一对应（`/api/*` 与对应命令的 `--json` 结构相同）。招聘、profile.toml（员工页「高级」标签）、记忆、lint 徽章在网页上都能走完整用户路径。网页打进了 app、只走 Tauri IPC（PLAN §4.31），`crew-verify web` 用一个**测试替身**把同一份页面放进 Chromium 驱动（见下面「网页」），这不是浏览器支持；真 app 的界面以 Windows 真机 + CDP 为准（以后补）。

`desktop/` 的 Tauri 外壳**不经过 `crew-verify`**（要真窗口和 Windows）：在 WSL2 里通过 `powershell.exe` 调 `scripts/windows/*.ps1` 在宿主 Windows 上安装、点按钮、截图、查进程，步骤见 `references/features/desktop.md`。它依赖的 `crew serve --exit-on-stdin-close` 在 Linux 上用 CLI 验证（`references/features/serve.md`）。

## 目录

```
.claude/skills/verify-crew/
├── SKILL.md                      ← 你正在读的
├── references/features/          ← Feature Map：一个功能一个文件，README 是索引
├── references/topbar-ink/        ← 顶栏一行的字形墨迹：rects.js（页面里取位置）+ ink.py（截图里找墨迹，超容差退出 1），见 features/workspace.md 的 ws-topbar-align
└── scripts/
    ├── crew-verify               ← 启动器：隔离环境、serve、CLI 驱动、清理
    ├── web.mjs                   ← 常驻 Playwright 会话 + 一步一个动作的客户端
    └── windows/                  ← 桌面外壳实机验证：install / run / ui / shot / procs / uninstall.ps1
                                     + check-ps1-bom.sh（提交前检查 .ps1 都带 UTF-8 BOM）
```

**谁读这个目录**：Claude Code 直接读项目里的 `.claude/skills/`；pi 原生只读 `~/.agents/skills/` 和项目 `.agents/skills/`，所以要显式挂上这个 skill——二选一：

- 启动时：`pi --skill .claude/skills/verify-crew/SKILL.md …`；
- 常驻：项目 `.pi/settings.json` 里 `{"skills": ["../.claude/skills/verify-crew"]}`（项目 settings 里的相对路径从 `.pi/` 目录算起）。

## 硬规则（先读，别跳）

1. **PATH 上的 `crew` 可能不是本仓库的构建**。所有 worktree 共用一个 cargo target（默认 `$HOME/.cache/cargo-target/crew-rs`，AGENTS.md「构建与磁盘」），别的 worktree 随时可能重编、换掉其中的 `debug/crew`，所以 `launch` 不用它：先 `make cli examples`（编完在锁内复制到本 worktree 的 `$CARGO_TARGET_DIR/by-worktree/<名字>-<cksum>/`），再把那份复制到 `<run>/bin/`，整场验证用 `<run>/bin/` 里的副本；`run.env` 的 `CREW_BIN` 指向它，`CREW_BIN_SOURCE` 记来源。`--no-build` 时用的是本 worktree 上一次 `make cli` 的副本。一律写绝对路径或走 `crew-verify`，它默认用本仓库构建出的 `debug/crew`（在 cargo 的实际输出目录里，即 `cargo metadata` 的 `target_directory`，同时认 `CARGO_TARGET_DIR` 与 `.cargo/config.toml`）。判断对不对：`crew-verify path` 打印的 run 目录下的 `run.env` 里 `CREW_BIN` 必须指到那个目录。
2. **只用临时 `CREW_HOME` 和临时 `HOME`**。`crew-verify launch` 会把两者都建在 run 目录里（`<run>/tmp/home`、`<run>/tmp/crew`），任何命令都通过它启动。绝不 export 真实的 `HOME` 或 `CREW_HOME` 去跑 crew：会污染 `~/.crew` 和 agent 的用户级配置目录（`~/.pi`、`~/.claude`、`~/.codex`）。
3. **外部程序全部用假的**：`CREW_HC`、`CREW_PI`、`CREW_CLAUDE`、`CREW_CODEX` 指向 cargo 的 target 目录下 `debug/examples/fake-hc` / `fake-agent`。真跑 hc 会连用户的 hc core，真跑 agent 会烧模型额度。
4. **证据写在仓库外**（DESIGN 第 4、10 条）。默认在 run 目录的 `evidence/`；任务要求交到指定目录时用 `--evidence /home/p3g4s/crew-rs-runs/<任务>/evidence`（脚本拒绝把证据或 run 目录放在仓库里）。
5. **cleanup 只杀自己启动的进程**：`crew-verify stop` 按 `run.env` 里记录的 PID + `/proc/<pid>/stat` 的 starttime + `CREW_HOME` 三重校验；不按进程名杀。
6. 发现产品缺陷：**不要改代码**，把复现步骤和截图写进证据与报告，交 Commander 决定。

## Launch

```bash
cd <仓库根>
.claude/skills/verify-crew/scripts/crew-verify launch \
    --run-dir ${TMPDIR:-/tmp}/crew-verify/$(date -u +%Y%m%dT%H%M%SZ) \
    --evidence /home/p3g4s/crew-rs-runs/<任务>/evidence
```

`--evidence` 可省（默认 `<run>/evidence`）；给了就建在指定位置，cleanup 不会碰它。

`--hc-fixture DIR` 让假 hc 报出一组在岗终端（`ls.json`、`ls-all.json`、`get/<地址>.json`），serve 和 `crew-verify cli` 用同一份（`cli -- revive` 之类会调 hc 的命令看到的也是它）；验证协作图、左栏实例树时用 `references/hc-fixtures/flow`（期望图见其 `README.md`）。不给时假 hc 没有任何终端。

只想要一个环境手工看看：`make verify`（= launch + doctor，run 目录默认 `$TMPDIR/crew-verify/make`，可用 `RUN=<目录>` 改），用完 `make verify-stop`。同一个 `RUN` 不能 launch 两次，先 stop。

`launch` 做这些事（每一步失败都会打印原因和提示，退出码 1=环境/校验、3=构建或外部程序）：

1. 检查 `--run-dir` 与 `--evidence` 都不在仓库里（否则拒绝），建 `tmp/home`、`tmp/crew`、证据目录，权限 700。
2. `make cli examples desktop/ui/dist/.built`（在共用 target 的锁内编 crew 与假程序、复制到本 worktree 的 `by-worktree/` 目录；前端源码比 `desktop/ui/dist/` 新时再构建 crew app 的页面产物，网页驱动的测试替身从那里读；`--no-build` 可跳过，**改了 `web/src/` 必须重建**）。`make web` 需要 Node ≥ 22.12（`package.json` 的 `engines`）与 pnpm 10（`packageManager` 锁定），且会跑 `pnpm install --frozen-lockfile`（要能访问 npm registry）。
3. 用 `env -i` 清空环境，只带白名单变量：临时 `HOME`/`USERPROFILE`、临时 `CREW_HOME`、假 `CREW_HC`/`CREW_PI`/`CREW_CLAUDE`/`CREW_CODEX`、`GIT_CONFIG_GLOBAL=/dev/null`、`TMPDIR=<run>/tmp`。
4. 种基线：`hire alice`（健康员工）与 `hire bob --mcp ghost`（lint 必报错的员工：mcp 里的服务器没定义），`--json` 输出存进 `evidence/seed-*.json`。
5. 起 `crew serve --port 0 --no-open`，等 stdout 首行 `http://127.0.0.1:<port>/?token=<hex>`（10 秒超时）。把 `PORT`/`TOKEN`/`URL`/`SERVE_PID`/`SERVE_START`/`PROJECT`/`MAIN_ROOT`/`RUN_HOME`/`RUN_CREW_HOME` 写进 `<run>/run.env`（600）。
6. 打印 run 目录、遮掉 token 的地址、证据目录。

**就绪的判据不是“进程起来了”**，而是 `doctor` 全绿：serve 打印了地址、带 token 能取到本项目、基线员工在列表里。`crew-verify launch` 已经等到了第一项，后面几项交给 doctor。

run 目录是这次验证的全部可变状态；同一个 run 里可以并排再起第二个（换 `--run-dir`），端口和 `CREW_HOME` 都不冲突。

拆除：`crew-verify stop`（见 Cleanup）。

## Doctor

```bash
cd <run 目录>            # 或 crew-verify doctor --run-dir <run>
crew-verify doctor
```

只读，逐项打印 `OK` / `FAIL` / `INFO`，任一 `FAIL` 退出码 1，此时**不要驱动**，先修：

- 二进制在、版本能打出来；
- `CREW_HOME`、`HOME` 都在 run 目录的 `tmp/` 下（防止误连真实数据）；
- 假 hc / 假 agent 可执行；
- serve 进程还活着、`/proc/<pid>/stat` 的 starttime 与 `run.env` 一致（PID 没被复用）、cmdline 是 `serve --port 0 --no-open`、进程环境里的 `CREW_HOME` 与本 run 一致；
- 带 `X-Crew-Token` 的 `/api/meta` 能取到项目根，且等于主仓库根或 `PROJECT`；
- 不带 token 的 `/api/staff` 返回 401（token 校验确实生效，不是谁都能读）；
- 基线员工 `alice`、`bob` 都在 `/api/staff` 里。

注意 `/api/meta` 的 `project.root`：crew 的项目根取**主仓库根**（`src/infra/project.rs`：worktree 与主仓库共用 key、一套项目记忆）。在 `crew-rs-wt/<branch>` 里启动时它报 `/home/p3g4s/crew-rs`，这是设计如此，不是 bug。

## Drive

### CLI

```bash
cd <run 目录>
crew-verify cli -- staff --json
crew-verify cli -- mem alice add --title "什么时候用、要做什么" "跨任务仍成立的结论" --project <项目根>
crew-verify cli -- lint            # 有问题时 exit 1
```

`cli --` 之后的参数原样交给这个 run 的 `CREW_BIN`（默认是 cargo 的 target 目录下 `debug/crew`），工作目录是 `PROJECT`（默认本仓库根），环境与 launch 相同。退出码就是 crew 的退出码（0 成功 / 1 校验失败 / 2 用法 / 3 外部命令）。**参数拼错不会退化成别的命令**，直接看 stderr。

### 网页

**测试替身**（PLAN §4.31）：页面只认 `window.__TAURI__`。`web start` 用 `scripts/tauri-shim.js` 在页面脚本之前注入一个假的 `__TAURI__`，页面的 IPC 命令（`api`、`term_open` 等，§4.31.1）经 Playwright 的 `exposeFunction` 交给 `web.mjs`，由 Node 带 `X-Crew-Token` 去请求本 run 的 `crew serve` HTTP 调试口（Node 发的请求不带 Origin）。页面是 `desktop/ui/dist/app.html`，由 Playwright 的 route 在假来源 `http://crew-app.verify` 下提供，响应头带产品的 CSP（读 `desktop/tauri.conf.json`，`style-src` 加上每次加载的 nonce，同 Tauri）。和真 app 的差别：`get_desktop` 报运行位置「本机」、`frame` 不是 `custom`（不画窗口按钮、没有拖动区）；`switch_location` 只记一条到 `web console`；流控 `term_ack` 不转（HTTP 下 serve 自己记 CREDIT）；外壳的重启与 `backend-restarted` 测不到。员工变更事件（PLAN §4.35）：替身连 serve 的 `GET /api/events/ws`，每条文本帧原样发成窗口事件 `serve-event`（同真外壳转 stdio 的 `EVENT` 帧），收到的每条记进 `crew-verify web serve-events`（`[{at, payload}]`）。产品代码里没有为替身留的开关。

先起驱动（一次），然后一步一个动作：

```bash
cd <run 目录>
PLAYWRIGHT_DIR=/home/p3g4s/habimotion/browser-acceptance/node_modules/playwright \
  crew-verify web start            # 起常驻 Chromium；--headless=false 可看着跑

crew-verify web text --selector 'main .body'      # 看当前页正文
crew-verify web click --selector '#staff .row[data-name="bob"]'
crew-verify web click --role tab --name '记忆'
crew-verify web click --selector '.cm-host[data-kind="profile"] .cm-content' --pos 400,300  # 元素内偏移，用来点正文下方空白
crew-verify web click --selector '.xterm-screen' --pos 20,22 --mod Control  # 按住修饰键点（终端里 Ctrl+单击链接）
crew-verify web hover --selector '#flow .node[data-staff="alice"]'  # 悬停才出现的界面（协作图消息线）
crew-verify web shot --out hire/after.png         # 相对路径落在 evidence/
crew-verify web size --size 1280x800              # 改视口（默认 1400x900；窄窗口对照用 760x640）
                                                  # 也可以 `web start --size 760x640` 一开始就用窄视口
COLOR_SCHEME=light LOCALE=en-US DPR=2 crew-verify web start   # 浅色 / 英文 / 高分屏：换浏览器上下文（替身里设置页改主题、语言
                                                  # 会报 set_app_config not allowed）；不给时深色、中文、DPR 1；
                                                  # 值写错（Light、DPR=abc、LOCALE=xx）直接退出 1，不回退
crew-verify web console                            # 页面 console error / pageerror / 4xx，应为 []
crew-verify web serve-events                       # 替身收到的 serve-event（时间 + 原文），数推送次数、查自激
```

`web.mjs` 把浏览器留在 daemon 里，每个子命令是一次动作，所以弹层、焦点、编辑器状态都保留。`crew-verify web` 会自动带 `RUN_DIR`/`URL`/`EVIDENCE`/`CHROME`。

playwright 不在仓库里：用 `PLAYWRIGHT_DIR` 指向任意已有的 `node_modules/playwright`（本机常用 `/home/p3g4s/habimotion/browser-acceptance/node_modules/playwright`），或用 `PLAYWRIGHT_PKG` 给模块名。**不要往仓库装 `node_modules`**。浏览器可执行文件由 `launch` 从真实 home 的 `~/.cache/ms-playwright/chromium-*/chrome-linux64/chrome` 自动找；找不到就 `CHROME=<path> crew-verify launch …`（Playwright 默认会找 `chromium_headless_shell-*`，本机没有）。

**网页已按第 1 阶段落地**：员工列表、员工详情（档案 / 记忆 / 日志 / 高级）、招聘、删除员工、lint 弹层都有真实网页入口，功能文件里的网页步骤可以直接驱动，CLI 入口仍是变更落盘的独立第二视角。

稳定句柄（都在 `web/src/` 的 React 组件里，改 UI 时以它为准；`web/src/shell/` 与 `web/src/pages/` 各自实现）：

| 目标 | 用法 |
|---|---|
| 员工列表行 | `--selector '#staff .row[data-name="alice"]'`（行内文本是名字 + 头衔） |
| 搜索框 | `--selector '#search'` |
| 招聘弹层 | `--selector '#hire'` 打开（左栏「员工档案」节标题行右端，左栏收起时先 `--selector '#aside-toggle'` 展开）；`--name '招聘' --exact --in 'dialog[open]'` 提交 |
| 弹层字段 | `--label 员工名 --in 'dialog[open]'`（字段名与 `dialog[open] .lbl` 完全一致：员工名 / agent / 头衔 / scope / projects / model / skills / mcp / args） |
| 标签页 | `--role tab --name '记忆'`（名字后面可能带计数，别加 `--exact`） |
| 界面语言 | 默认中文（驱动的浏览器 `locale` 是 `zh-CN`，本表和功能文件的文案按中文写）；要看英文界面到设置页（顶栏 `#settings`）点 `--selector 'input[name="crew-language"][value="en"]'`，选择记在 localStorage 里，同一次驱动会话内一直有效，点 `[value="zh-CN"]` 切回中文。顶栏没有语言 / 主题按钮（用户 2026-11-29），主题同样在设置页：`input[name="crew-theme"][value="light"|"dark"]` |
| 记忆输入 | 标题 `--selector 'main .mem-add input[aria-label="标题"]'`、正文 `--selector 'main .mem-add textarea'`，点 `添加`（`--in 'main .mem-add'`）或正文框 Ctrl+Enter；计数 `main .mem-add .count`（超限带 `over`）；相似 409 的候选在 `main .mem-add [role="alert"]`（`更新这条` / `仍然新增`）；编辑弹层 `#memory-edit-title`、`#memory-edit`。细节见 `references/features/memory.md` |
| 文档编辑区 | 档案的 `DocPane`，选择器带 `.cm-host[data-kind="profile"]` 前缀；保存 `--selector '#save-btn'`（只挂可见面板）。编辑区没有自己的框和滚动条，正文撑满整页、只在 `main` 上滚动，点正文下方空白等于点文末——加 `--pos x,y` 点元素内任意位置 |
| toast | `crew-verify web toast`（读 `#toast-msg` 的文本、class、role、aria-live、hidden） |
| 员工页按钮 | `--name '删除…' --exact`；删除弹层内的 `删除` 要加 `--in 'dialog[open]'`（页面上另有同名按钮）。profile.toml 在「高级」标签里改，保存用 `--selector '#advanced-save'`，字段用 `--in '#main'` |
| lint 徽章 | `--selector '#lint-badge'`：**只在有 lint 问题时出现**，形态是警告图标 + `N`（干净时只有勾图标、没有文字；`/api/lint` 失败时是警告图标 + `?`），图标在 `svg` 里、文本拿不到符号，判态用 `data-state`（`problems` / `ok` / `error`）或 `aria-label`；点开是全部问题的弹层 |
| lint 警告条 | `--selector 'main .lint-warn'`（员工详情页顶部，仅该员工有问题时出现） |
| 协作图入口 / 页面 | `--selector '#flow-link'`（顶栏）→ 页面根 `#flow`（`location.hash` 是 `#flow`） |
| 协作图节点 | `#flow .node[data-address="t14m"]`（React Flow 自绘节点，是 `div`，点它本身即可，不必再指定文字）；员工节点另带 `data-staff`，都带归一后的 `data-status`；点或聚焦后回车跳 `#term/<地址>`（组头 `data-kind="root"` 也是） |
| 高亮路径 | `.node.lit`、`.edge.lit`（working 员工到根） |
| 连线 | `.edge[data-from][data-to]`；`data-kind="parent"` 是父子边（消息连线与活动日志已在 2026-11-27 删除，PLAN §4.17） |
| 布局切换 | `#flow-layout button[data-layout="tree"]` / `[data-layout="radial"]`，当前的带 `aria-pressed="true"`；拖过的节点用 `#flow-reset`（只有图标）复位 |
| 全屏 | `#flow-fullscreen`（`aria-pressed`）；全屏时 `#flow` 类 `full`（页面内 fixed 铺满视口，不用 Fullscreen API） |
| 终端页 | 入口：左栏实例行 `#instances .row[data-address="<地址>"] .inst-open`（整行可点，`aria-label`「打开 <名字> 的终端」；组头的上级终端也是）→ `#term/<地址>`；行的内容是「名称 + 任务 → 状态图标」（`.inst-st`，状态文字只在 `aria-label` 和悬停提示 `.tooltip` 里（页面上没有原生 `title` 提示，PLAN §4.14「悬停提示」），行尾不再有 ⓘ 和状态文字；档案从左栏「员工」一节 `#staff .row[data-name]` 进）；终端页没有顶栏，状态在 `.term-stage[data-state]`（`connecting` / `live` / `idle`），断开满 1 秒 / 连不上 / 出错时才有 `.term-notice`（`.lost` / `.offline` / `.failed`；终端退出时格子直接移除、没有提示层，见 `references/features/workspace.md` 的 `ws-exit`）；画布容器 `.term-host`（`data-renderer` = `webgl`/`dom`、`data-cols`、`data-rows`）、`.term-stage[data-theme-id]`；终端设置在全局顶栏 `#settings` 的设置页，`#settings/terminal` 直接跳到（`#settings-terminal` 一节，配色 `#term-theme-auto` 开关（Radix Switch，状态看 `aria-checked` / `data-state="checked|unchecked"`，没有 `input.checked`）与 `#term-theme-dark` / `#term-theme-light` / `#term-theme` 下拉框，`#term-settings-reset` 恢复默认）。打开就能键入，没有接管按钮；在左栏切换实例复用同一个画布；画面里的 OSC 8 链接 Ctrl+单击直接开（`web click --mod Control`），不弹确认框。细节见 `references/features/terminal.md` |
| 右键菜单 | `#ctx-menu`（`role="menu"`，`aria-label` 是「<名字> 的操作」），项是 `#ctx-menu [data-id="edit"|"delete"|"profile"|"stop"]`（实例行 / 组头 / 协作图节点的「退出」，**任何一行都不弹确认、成功也不弹 toast**，用户 2026-11-30 12:34 / 追加 B）；用 `crew-verify web rightclick --selector …` 或聚焦后 Shift+F10 打开，Esc / ↑↓ / Enter / 点外面关 |
| 行的拖动调序 | 员工行 `#staff .row[data-name]` 与实例行 `#instances .row[data-address]` 都可拖：`crew-verify web drag --from CSS --to CSS [--pos x,y]`（`--pos` 是落点在 `--to` 内的偏移，上半 → 插到它前面）；顺序存在 localStorage：`crew-staff-order` / `crew-inst-order`（在岗树只能在同一上级内调序）；键盘 Alt+↑/↓，拖动的行带 `.dragging`、落点带 `.drop-before` / `.drop-after` |
| 左栏收起 / 展开 | `--selector '#aside-toggle'`：左栏展开时在左栏顶部 `.aside-head`（`aria-expanded="true"`），收起后在顶栏左端（`"false"`）；同一时刻只有一个。左栏占满左侧整个高度，顶栏 `header` 只盖主区（`staff.md` 的 `staff-layout`） |
| 左栏宽度 | 拖动条 `.aside-handle`（`role="separator"`，`aria-valuenow` 是当前宽度 px；方向键 / Home / End / Enter 可调，双击复位）；宽度存在 localStorage：`crew-aside-w`；收起左栏时拖动条不渲染 |

`--in CSS` 把 `--name` / `--label` 的查找范围限定在某个容器里，页面上有同名按钮或重复标签时用它消歧义（最常见的就是 `--in 'dialog[open]'`）。

右键用 `crew-verify web rightclick --selector CSS`；双击用 `crew-verify web dblclick --selector CSS`（两下真实的 click，前一下的副作用跑完再判断，测「双击进编辑」这类交互）；拖放用 `crew-verify web drag --from CSS --to CSS [--pos x,y]`（Playwright 的 `dragTo`，会派发真实的 `dragstart` / `dragover` / `drop`）。

`web text` / `web aria` 不给选择器时取整页；`web aria --out x.txt` 会把 ARIA 快照写进证据目录。`web eval --js '表达式'` 只用来读状态，别用它代替点击。

### 两个通用招式

有些缺陷只在“请求还没回来”或“内容比视口长”时出现，光点一遍看不出来。这两招在评审里各抓到过一个真问题，验证竞态和布局时先照着做：

**1. 给请求加延迟，复现切换竞态。** 页面里连续点两个对象（员工、项目、标签页），如果新请求还没回来时界面仍显示旧数据，这就是竞态。用 `eval` 在 `fetch` 上挂延迟，再按正常路径点击，然后在等待期间读页面状态：

```bash
# 只延迟目标接口，其他请求照常；原 fetch 存在 window.__origFetch，收尾时还原
crew-verify web eval --js '(window.__origFetch = window.__origFetch || window.fetch, window.fetch = (u, o) => /\/api\/staff\/bob/.test(String(u)) ? new Promise(r => setTimeout(() => r(window.__origFetch(u, o)), 4000)) : window.__origFetch(u, o), "patched")'
crew-verify web click --selector '#staff .row[data-name="bob"]'
# 等待期内（还没到 4 秒）读“此刻屏幕上是什么”
crew-verify web eval --js '({hash: location.hash, selected: document.querySelector("#staff .row.sel")?.dataset.name, h1: document.querySelector("main h1")?.textContent, docHead: document.querySelector(".cm-host[data-kind=\"profile\"] .cm-content")?.textContent.slice(0, 40)})'
crew-verify web shot --out race/during.png
# 4 秒后再读一次，两相比较：期间若 h1/docHead 还是上一个人的，就是 bug
crew-verify web eval --js '({h1: document.querySelector("main h1")?.textContent})'
crew-verify web eval --js '(window.fetch = window.__origFetch, "restored")'
```

判据：等待期内的 `h1` / 正文必须是新对象的，或者是明确的加载态；出现旧对象的内容就是缺陷（证据要留下 `during` 与 `after` 两份 JSON + 截图）。同理可用于“保存过程中切走”的场景：延迟 `PUT`，在未返回时切到另一个对象，看是否把 A 的正文/ETag 写进 B。

**2. 检查滚动归属：`main` 可滚动、`header.top` 恒为 0。** 整页滚动（顶栏跟着走）和“只有内容区滚动”看起来很像，截图分辨不出。长内容页和短内容页各测一次：

```bash
crew-verify web eval --js '({viewport: innerHeight, rootDisplay: getComputedStyle(document.querySelector("#root")).display, rootH: document.querySelector("#root").getBoundingClientRect().height, mainScrollable: (m => m.scrollHeight > m.clientHeight + 1)(document.querySelector("main")), docScrollH: document.documentElement.scrollHeight})'
crew-verify web eval --js '(window.scrollTo(0, 9999), {scrollTop: window.scrollY, headerTop: document.querySelector("header").getBoundingClientRect().top})'
```

判据：`mainScrollable` 为 `true`（内容确实在内容区里滚），`window.scrollY` 与 `headerTop` 保持 `0`；若 `scrollY > 0` 且 `headerTop < 0`，说明外层容器没接住高度（典型原因：React 的 `#root` 插在 `body` 和 `.app` 之间，把 `body` 的 flex 链断开了；`header` 现在在 `.app` 右列的 `.main-col` 里）。短页面再查一次左栏：`aside` 的 `top` 为 0、高度等于视口（左栏占满左侧，顶栏不再压在它上面）。

## Evidence

一次验证至少留下这些（都写进 `crew-verify path --evidence` 指向的目录，**仓库外**）：

1. **动作**：每条驱动命令本身（命令、选择器、输入值）。跑的时候把 `crew-verify` 的 stdout 一并 `tee` 到 `evidence/logs/<功能>.log`。
2. **可见结果**：`web shot --out <功能>/after.png`（关键状态一张），必要时 `web aria --out <功能>/after.txt`；CLI 用 `--json` 输出存档。
3. **副作用**（最容易被跳过，也最能证明真的写盘了）：
   - 招聘 / 删除员工：`crew-verify cli -- staff --json`，以及 `crew-verify cat staff/<name>/profile.toml`；
   - 记忆：`crew-verify cli -- mem <name> list --json` 与 `crew-verify cli -- mem <name> log --json`（日志里有 `op`/`action`/`by`/`ts`/`undone`）；
   - lint：`crew-verify cli -- lint` 的退出码和 stderr（有问题 exit 1）；
4. **干净度**：`crew-verify web console` 应为 `[]`（见下面“已知噪声”）。

证明标准：走用户路径（点按钮、敲命令），不调内部函数；采动作与结果两侧；除可见内容外验证副作用；只在“真实环境本来就要隔离的外部系统”上用假的（这里的 hc 与 agent 就是这一类）；报告里写清哪些证据是替身跑出来的。

## Cleanup

```bash
cd <run 目录>
crew-verify stop        # 或 crew-verify stop --run-dir <run>
```

顺序：先让网页驱动 `/quit` 并等它退出（必要时才 SIGKILL，且先校验 `/proc/<pid>/cmdline` 还是 `web.mjs`）→ 删 `web.env` → 校验 serve 的 starttime 与 `CREW_HOME` 后 `TERM`，10 秒不退再 `KILL` → `rm -rf <run>/tmp`（临时 HOME/CREW_HOME）→ 删 `run.env`。

**保留**：`evidence/`、`serve.out`、`serve.err`、`build.log`、`web.log`。cleanup 之后要能继续打开截图复核；`run.env` 没了之后 `crew-verify path` 会报“找不到 run.env”，这是预期的，证据路径记在报告里。

## Helpers

两个脚本，都可执行，无第三方依赖（除 `node` 与按需的 playwright）：

### `scripts/crew-verify`

```
crew-verify launch [--run-dir DIR] [--evidence DIR] [--project DIR] [--no-build]
crew-verify doctor
crew-verify cli -- <crew 参数…>
crew-verify web <动作…>          # start/stop/open/click/fill/select/type/press/wait/text/aria/toast/console/shot/eval/url
crew-verify path [--run|--home|--crew-home|--evidence|--project]
crew-verify cat <相对 CREW_HOME 的路径>
crew-verify status
crew-verify stop
```

除 `launch` 外都在“当前目录的 run.env”或 `--run-dir` 指定的 run 上工作。`crew-verify <命令> --help` 打印用法。

### `scripts/web.mjs`

一般不用直接调（`crew-verify web` 会带好环境）。需要脱离包装时：`RUN_DIR=<run> URL=<带 token 的地址> APP_DIST=<项目>/desktop/ui/dist EVIDENCE=<证据目录> PLAYWRIGHT_DIR=<…> node scripts/web.mjs <动作>`。`web open --url` 收 `#路由`（如 `#staff/bob`）或 serve 打印的地址（只取 `#` 之后的部分），都打开替身里的 app.html。`web console` 除了页面的 console error，还列出 `api <状态> <方法> <路径>`（替身转给 serve 的 4xx/5xx）。daemon 只绑 `127.0.0.1` 的随机端口，每个请求要 `X-Verify-Token`（在 `<run>/web.env` 里）。

## 已知噪声与陷阱

- **favicon 404**：替身的来源不提供 `/favicon.ico`，浏览器每次加载都报一条 404。`web.mjs` 已把它从 console 事件里过滤；其余 4xx/5xx（含 `api …` 行）都会出现在 `web console` 里，别忽略。
- **CodeMirror 不能逐段输入**：`type` 一次插入整段文本（带 `\n`）可靠；先输入一行、再按回车、再输入下一行，内容会错位。用 `--value $'## 标题\n- 第一行\n- 第二行'` 一次写完。
- **worktree 共享项目 key**：在 worktree 里验证，记忆的“本目录不注入”按主仓库判断。这正是 Q1 的设计，别当成缺陷。
- **lint 没有标签页，徽章与警告条范围不同**：`#lint-badge` 是全部文件的问题数（点开列全部），`main .lint-warn` 只列当前员工的问题；没问题时两者都不出现（徽章 `hidden`），不要用“文本为空”当断言。
- **弹层字段用 `--label` 而不是 `getByLabel`**：字段的 help 文本里也会出现别的字段名，ARIA 标签可能命中两个控件。
- **`--run-dir` 要用短路径**：Chromium 的 `SingletonSocket` 路径有长度上限，run 目录放在很深的 scratchpad 里会报 `Socket path too long … SingletonSocket`，网页驱动起不来。用 `mktemp -d /tmp/cvr.XXXX` 这类短路径；证据目录（`--evidence`）不受影响，可以照旧放任务目录。
- **`windows/run.ps1` 必须后台跑**：它用 `Start-Process -RedirectStandardError` 起外壳，从 WSL 调 `powershell.exe` 时这个调用不会返回（外壳开着就一直挂着）。写成 `nohup … -File run.ps1 -Tag n1 &`，等 5～7 秒再截图/点按钮；关窗后那个后台 powershell 自己退出。
- **`windows/*.ps1` 必须带 UTF-8 BOM**：Windows PowerShell 5.1 没有 BOM 时按系统 ANSI 代码页读脚本，中文注释会把紧跟的一行吞进注释（`install.ps1` 表现为 `no setup in …`，`run.ps1` 表现为静默不动）。改完跑 `scripts/windows/check-ps1-bom.sh`（exit 0 才提交）；手工补 BOM：`printf '\xEF\xBB\xBF' | cat - x.ps1 > x.ps1.b && mv x.ps1.b x.ps1`。不要改成“注释都用英文”绕过。
- **`windows/ui.ps1` 点「高级」这类折叠标题**：`<summary>` 在 UIA 里也是 Button，但只支持 `ExpandCollapsePattern`，没有 `InvokePattern`。脚本已自动退化（先试 Invoke，再试 Expand/Collapse，输出 `EXPANDED` / `COLLAPSED`），不要再用 `shot.ps1 -ClickX/-ClickY` 补（要抢前台、会移动鼠标，还常常点不中）。
- **改了 `web/src/` 要重建页面产物**（`launch` 默认会做：`make cli examples desktop/ui/dist/.built`）：网页不再嵌进 crew，替身每次从 `desktop/ui/dist/` 读，前端源码比它新时才重建；要无条件重建就先 `make web`。`--no-build` 不重建，`web start` 找不到 `app.html` 会报错。

## Feature Map

`references/features/README.md` 是索引：员工页、招聘/删除员工、记忆、lint，各一个文件，写明用户视角的入口、驱动命令、可观察的终态和坑。**地图列了多个入口时，只驱动一个不算完整证明**；没有对应入口的证据就在报告里写“未驱动”。

`desktop.md` 是 Windows 实机步骤，不走 `crew-verify`；`serve.md` 覆盖外壳依赖的 serve 生命周期（token、`--exit-on-stdin-close`、父进程被 `kill -9`）。

## 相关的 make 目标

- `make check`：提交前六条（`web`、`web-check`、`web-test`、`fmt-check`、`clippy`、`test`；`clippy` 与 `test` 也会先跑 `make web`）；`make check-all`：再加两边的 Windows 交叉 clippy 和桌面外壳三条，合并前用。
- `make verify` / `make verify-stop`：见 Launch。
- `make desktop-installer`：出 cargo 的 target 目录下 `installer/crew-<版本>-x64-setup.exe`，`desktop.md` 的输入。
- `make desktop-win MODE=release`：只要外壳 exe、不要安装包时用（release 不弹控制台窗口）。
