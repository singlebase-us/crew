# 前端开发：调试 crew app 的界面

页面（`web/`）只在 crew app 里跑，只经 Tauri IPC 和外壳说话（PLAN §4.31）。开发时有两种后端，都能热更新：

| 模式 | 后端 | 用途 |
|---|---|---|
| 真后端（`make app-dev`） | 本 worktree 编出的 `crew serve --stdio`，`CREW_HOME` 用临时目录 | 改界面同时看真实数据流（招聘、记忆、终端） |
| mock（`make app-mock`、`make web-mock`） | `web/dev/mock` 的假后端，不要 crew、不要 hc | 只改界面、样式；没装 Rust 或 hc 的机器 |

三样东西组成开发模式，正式版里都没有：

- **vite dev server**（`http://127.0.0.1:5173`）：`web/vite.config.ts` 的 `server`。选择页（`desktop/ui`）也由它提供（`chooserDev` 插件把 `/`、`/index.html` 映射过去）。
- **开发版外壳**：`cargo build -p crew-desktop`，不带 `tauri/custom-protocol`（安装包带，见 `scripts/desktop-installer.sh`），构建时用环境变量 `TAURI_CONFIG` 合并 `desktop/tauri.dev.conf.json`：
  - `devUrl` 指向 vite；
  - `identifier` 换成 `dev.herdrcrew.desktop.dev`，配置文件、localStorage 都和正式安装的 app 分开。
- **开发开关**（`desktop/src/dev.rs`，只在 `tauri::is_dev()` 时生效）：
  - `CREW_DEV_CREW`：选择页「crew 路径」留空时用这个 crew；
  - `CREW_DEV_HOME`：作为 `CREW_HOME` 交给 serve；
  - `CREW_DEV_MOCK=1`：不启动 serve，直接打开员工界面。

**devtools**：开发版（debug 构建）里右键「检查」或 F12 打开；正式安装包是 release 构建，又没开 Tauri 的 `devtools` feature，所以没有 devtools。

## 各平台

### Linux（含 WSLg）

```bash
make app-dev      # 真后端
make app-mock     # mock
```

- `scripts/app-dev.sh` 依次做三件事：编本 worktree 的 crew（`make cli`）和开发版外壳，起 vite，再起外壳。
- 第一次会出现选择页，选「本机」、crew 路径留空即可，之后记在开发版自己的配置里。改 `web/src` 或 `desktop/ui/src`，窗口里就热更新。
- `Ctrl+C` 同时结束 vite 和外壳。
- 要指定数据目录：`CREW_DEV_HOME=/path make app-dev`。
- 真后端用的是你机器上的 hc core：左栏会列出你真实的终端，在页面里新开或结束 shell 是真的操作。只想看界面就用 mock。

### WSL + Windows（代码在 WSL，窗口在 Windows）

```bash
make app-dev-windows    # 真后端：crew serve 跑在发行版里，经 wsl.exe 的 stdio
make app-mock-windows   # mock
```

- 脚本先交叉编译 Windows 开发版，放到 `%LOCALAPPDATA%\crew-dev\`，和正式安装的 `Programs\crew` 分开。
- 它从 WSL 起 vite，再在 Windows 上启动这个 exe。`CREW_DEV_CREW` 是本 worktree 编出的 Linux crew。
- 第一次在选择页选 WSL 发行版、路径留空。开发版带控制台窗口，外壳和 serve 的日志都在里面。
- Windows 经 WSL 的 localhost 转发连 `127.0.0.1:5173`。mirrored 网络和默认 NAT 的转发一般都通。
- **转发不通时**（窗口一直空白、控制台报连接失败）：
  1. 在 WSL 里 `CREW_DEV_HOST=0.0.0.0 make app-dev-windows`；
  2. 把 `desktop/tauri.dev.conf.json` 的 `devUrl` 临时改成 `http://<WSL 的 IP>:5173/`（`hostname -I` 第一个），重新运行；
  3. 防火墙提示时允许 node。这个改动别提交。

### 原生 Windows（vite、crew.exe、外壳都在 Windows）

需要 Node ≥ 22.12、pnpm 10、Rust（MSVC 或 GNU 工具链）、WebView2。在 PowerShell 里：

```powershell
pnpm install --frozen-lockfile
cargo build --bin crew                       # 后端（mock 不需要）
$env:TAURI_CONFIG = Get-Content desktop\tauri.dev.conf.json -Raw
cargo build -p crew-desktop                  # 开发版外壳
Start-Process pnpm -ArgumentList 'exec','vite','--config','web/vite.config.ts'   # 另一个窗口里跑着
$env:CREW_DEV_CREW = (Resolve-Path target\debug\crew.exe).Path
$env:CREW_DEV_HOME = (New-Item -ItemType Directory "$env:TEMP\crew-dev-home" -Force).FullName
.\target\debug\crew-desktop.exe              # 选择页选「本机」，路径留空
```

- mock：vite 前先设 `$env:CREW_MOCK = '1'`，外壳前设 `$env:CREW_DEV_MOCK = '1'`，不用编 crew。
- `make` 的目标依赖 bash 和 flock，在原生 Windows 上不可用，所以这里直接用 cargo / pnpm。

### macOS

和 Linux 相同：`make app-dev` / `make app-mock`。需要 Xcode 命令行工具、Node、pnpm、Rust。

- Makefile 用 `flock` 给共用的编译缓存加锁，macOS 默认没有：`brew install flock`。
- 也可以照「原生 Windows」那几步直接用 cargo 和 pnpm。

## mock

- **数据**：`web/dev/mock/data.ts`，包括员工、档案、记忆、lint、在岗实例与 shell、协作图、config.toml、终端问候语。改了保存，页面会整页重载，mock 后端从这份数据重新开始。
- **路由**：`web/dev/mock/backend.ts`，按 `web/src/api/endpoints.ts` 的路径回复；没覆盖的路径回 404 并提示去哪里加。写操作（招聘、改档案、加记忆、开 shell、结束终端）只改内存。
- **终端**：打开时显示一屏问候，键入原样回显，回车换行。
- **外壳**：`web/dev/mock/install.ts` 装一份假外壳 `__CREW_MOCK_TAURI__`。`web/src/api/ipc.ts` 只在 `__CREW_DEV__` 为真（vite dev）时认它。
- **在浏览器里打开**：`make web-mock`，然后打开 `http://127.0.0.1:5173/app.html`。没有窗口按钮，「切换 WSL 环境」只在控制台记一行。
- **正式版里没有这些**：`__CREW_DEV__` 在正式构建里是 `false`，那段代码被裁掉；mock 由只在 dev server 生效的插件注入。`web/bundle.test.ts::the app bundle carries no development-only code` 检查产物里没有 mock 的痕迹（在 `make check` 里）。

## 常见坑

- **端口 5173 被占**：vite 是 `strictPort`，会直接退出。先结束占用的进程（另一个 `make app-dev` 或 `pnpm dev`）。
- **开发版和正式版的数据分开**：开发版的选择、语言、主题、标签页都存在 `dev.herdrcrew.desktop.dev` 下，不会改正式 app 的设置。
- **共用编译缓存**：开发版外壳和 `make desktop-check` 用的是同一个 `crew-desktop` 产物，`TAURI_CONFIG` 不同会互相触发重编（几十秒）。这是正常的。
- **CSP**：dev server 的页面没有正式版的 CSP（vite 的热更新要内联脚本），所以内联样式之类的问题在开发时看不出来。提交前跑 `make check`（`web/bundle.test.ts` 检查产物），装一次正式版看。
- **改了 Rust（外壳或 crew）**：热更新只管前端。重新运行 `make app-dev`，它会重编。
