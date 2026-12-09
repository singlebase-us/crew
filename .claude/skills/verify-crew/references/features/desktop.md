# 桌面外壳（Windows 实机）

`desktop/` 是 Tauri 外壳（DESIGN 第 15 条，PLAN §4.12）：用户装一个 `setup.exe`，打开后只选运行位置（本机 / WSL 发行版）点「启动」，外壳找到 crew、启动 `crew serve --port 0 --no-open --exit-on-stdin-close`，用 WebView 打开它打印的地址。本机模式用安装目录里自带的 `crew.exe`；WSL 模式在发行版里自动探测 crew-rs（登录 shell 的 PATH，再查 `~/.cargo/bin`、`~/.local/bin`、`/usr/local/bin`、`/usr/bin`，用 `serve --help` 排除没有 `serve` 的旧版和别的程序），结果缓存在外壳配置的 `found` 里。路径和工作目录收在默认折叠的「高级」里，手填 = 固定使用。

这一块**不能用 `crew-verify launch` 驱动**：它要真窗口和 Windows。在 WSL2 里的 Linux 仓库上，通过 `/mnt/c/Windows/System32/WindowsPowerShell/v1.0/powershell.exe` 调本目录的 `scripts/windows/*.ps1` 在宿主 Windows 上操作。

## Sub-features

- `desk-install` `setup.exe /S /D=<目录>`：exit 0；目录里有 `crew-desktop.exe`、`crew.exe`、`WebView2Loader.dll`、`uninstall.exe`；开始菜单 `crew.lnk`；HKCU 卸载项 `dev.herdrcrew.desktop`。
- `desk-chooser` 全新配置打开：只有运行位置与「启动」，「高级」折叠。
- `desk-native` 本机模式不填路径点「启动」→ 员工页；stderr `使用 …\crew.exe（Bundled）`。
- `desk-reopen` 有保存的选择时再次打开：立刻只出现员工窗口（WSL 标题 `crew (WSL: <发行版>)`），首帧是主界面骨架屏（`#boot[data-phase=connecting]`，`#boot-status` 写正在连接哪里），连上后换成真界面；选择页窗口不出现。启动失败时同一窗口显示失败屏（`#boot[data-phase=failed]`、`#boot-error`、`#boot-retry`、`#boot-switch`），不出现选择页。
- `desk-wsl-detect` WSL 模式不填路径 → 探测到 crew-rs 进员工页（stderr `（Detected）`，再开为 `（Cached）`）。
- `desk-wsl-missing` 发行版里没有可用 crew-rs → 「在 <发行版> 里没有找到 crew-rs」+ 安装提示 + 被排除的候选及原因，「高级」自动展开；缓存失效时清空 `found` 并重新探测。
- `desk-no-orphan` 正常关窗与 `taskkill /F` 强杀外壳后，`crew.exe` / `wsl.exe` / Linux 侧 `crew serve` 都在 1 秒内消失（依赖 `serve.md` 的 `--exit-on-stdin-close`）。
- `desk-serve-died` 本机模式 `crew serve` 自己退出时员工窗口换成失败屏（`#boot-error` 有退出码，`#boot-stderr` 有 stderr）；点 `#boot-retry` 回到骨架屏再连上。
- `desk-busy` app 运行中再运行安装包 → exit 2，安装目录不变；运行中运行卸载程序 → 什么都不删。
- `desk-uninstall` 关掉 app 后 `uninstall.exe /S` → 安装目录、`crew.lnk`、卸载项都删除；外壳配置与 `~/.crew` 保留。
- `desk-wsl-keepawake` WSL 模式启动后 Linux 侧 `ps -eo pid=,args= | grep '[c]rew-keep-awake'` 恰好一行；关掉窗口、托盘退出外壳后仍是那一行（记录 pid 不变）；`wsl.exe --list --running` 在 30 秒后仍列出该发行版；在设置页切到本机模式「启动」后该进程消失（`config.json` 的 `last` 变成本机，属正常）。
- `desk-wsl-restart` WSL 模式员工页打开时 Linux 侧 `kill <crew serve pid>` → 约 1 秒后页面自己恢复（标签与终端 attach 重连），`err-<Tag>.txt` 有 `crew serve exited (` 与 `restarting it`，不出现选择页。
- `desk-wsl-path` 在发行版 `~/.bashrc` 末尾 `export PATH="$HOME/.crew-path-probe:$PATH"` 并放一个可执行 `crew-path-probe`；点「启动」进员工页后 `err-<Tag>.txt` 有 `the login shell PATH in <发行版> changed`；再启动一次，员工页的 `crew run` 能查到该工具（`which crew-path-probe`）——第一次启动不生效是设计（下次启动才用新 PATH）。测完删掉那两行。
- `desk-wsl-coldstart` `wsl.exe --shutdown` 后立刻打开外壳（保存的 WSL 选择）→ 不出现「10 秒内没拿到地址」；`wsl.exe --list --running` 在启动过程中就列出发行版。WSL 服务本身卡住时（难以稳定复现）选择页应显示「WSL 没有响应」，而不是一直加载。

## How to get to it (user POV)

- 开发机上出安装包：`make desktop-installer` → cargo 的 target 目录下 `installer/crew-<版本>-x64-setup.exe`（`makensis` 自动解包到同一目录下的 `tools/nsis`，不需要 sudo）。
- 用户：双击 `setup.exe` → 开始菜单「crew」→ 选择页 → 「启动」；员工页「设置」→「WSL 环境」可查看并切换（托盘菜单只有「打开窗口」「退出」）。

## Driving it with crew-verify

Preconditions:
- Windows 11 宿主 + WSL2；`make desktop-installer` 成功。
- 先记下外壳配置 `%APPDATA%\dev.herdrcrew.desktop\config.json` 是否存在，存在就备份，测完恢复（它是用户的真实配置）。
- 测试目录固定 `%TEMP%\crew-accept`，把安装包拷进去：`cp <cargo 的 target 目录>/installer/crew-*-x64-setup.exe /mnt/c/Users/<用户>/AppData/Local/Temp/crew-accept/`。
- 下面 `PS` 指 `powershell.exe -NoProfile -ExecutionPolicy Bypass -File <Windows 路径>\<脚本>.ps1`；脚本先拷到 Windows 侧目录（PowerShell 不认 `\\wsl.localhost` 下脚本的执行策略时最省事）。
- **数据隔离**：`run.ps1` 给外壳设临时 `CREW_HOME`（本机 `%TEMP%\crew-accept\crewhome`；WSL 用 `WSLENV=CREW_HOME/u` 传 `/tmp/crew-accept-wslhome`），不碰真实 `~/.crew` 与 `%USERPROFILE%\.crew`。

步骤：
- `desk-install` → `PS install.ps1` → 打印 `setup exit=0`、四个文件、`lnk target`、卸载项字段。
- `desk-chooser` / `desk-native` → `PS run.ps1 -Tag n1`，`PS shot.ps1 -Title crew -Out <png>` 截选择页，`PS ui.ps1 -Name 启动` 点按钮（UI Automation 的 InvokePattern，不抢焦点），再截员工页；`%TEMP%\crew-accept\err-n1.txt` 里有 `（Bundled）`。`PS ui.ps1 -List` 可列出窗口内所有控件名。
- `desk-reopen` → 关窗后再 `PS run.ps1 -Tag n2` → 截图直接是员工页。
- `desk-reopen` 的窗口顺序 → `PS watch.ps1 -Tag r1 [-Mode wsl] -Seconds 6 -ShotAt 3000`：自己启动外壳、每约 15 ms 记录它的顶层窗口（标题 / 可见 / 类名）变化到 `watch-r1.txt`，按 `-ShotAt`（毫秒，逗号分隔）给可见的 `Tauri Window` 截图，结束时强杀外壳、stderr 写 `err-r1.txt`。有保存的选择时，日志里应只出现一个 `class=Tauri Window`（员工窗口）；本机模式标题同为 `crew`，靠截图区分。
- 设置页「WSL 环境」→ 员工页点左栏底部的「设置」图标，截图应有「WSL 环境」一节和当前值（WSL 下只有发行版名如 `Ubuntu`；本机是 `不使用（本机）`）；`PS ui.ps1 -Name 切换 WSL 环境…`（英文界面 `Switch WSL environment…`）→ 员工窗口关掉、选择页带表单出现，选另一个位置「启动」后员工窗口标题随之变化。浏览器直接打开 serve 地址时设置页没有这一节。托盘菜单只有两项（`PS traychoose.ps1` 已删除）。
- `desk-wsl-detect` / `desk-wsl-missing` → `PS run.ps1 -Tag w1 -Mode wsl`；要制造「找到」就临时放一个 crew-rs 到 `~/.local/bin/crew`（先确认原本不存在，测完删除），要制造「找不到」就保证 PATH 与常见目录里没有带 `serve` 的 crew。
- `desk-no-orphan` → `PS procs.ps1` 记录进程 → `taskkill.exe /F /PID <crew-desktop pid>`（或 `PS shot.ps1 -Title crew -Close` 正常关窗）→ 1 秒后再 `PS procs.ps1` 只剩 `--end--`；WSL 模式再在 Linux 侧 `ps -eo pid,args | grep '[s]erve --port 0'`。
- `desk-busy` / `desk-uninstall` → app 开着时 `PS install.ps1` 应得 `setup exit=2`；关掉后 `PS uninstall.ps1` → 三个 `exists: False`。

证据：每张截图、每个脚本的输出、外壳 stderr（`err-<Tag>.txt`），写进仓库外的证据目录。清理：卸载、删 `%TEMP%\crew-accept`、`/tmp/crew-accept-wslhome`、临时放的 `~/.local/bin/crew`，恢复外壳配置。

- WSL 模式下的保活进程与自动重启都要看完 `err-<Tag>.txt`，判「没生效」不要只看窗口。
- 测 `desk-wsl-path` 之后一定要删掉 `~/.bashrc` 里加的两行，否则会污染用户的下一次登录 shell（外壳只读它、不改它）。

## Gotchas

- 截图必须用 `PrintWindow`（`shot.ps1` 已用 `PW_RENDERFULLCONTENT`）；`CopyFromScreen` 只拍到壁纸。
- 从 WSL 调 `powershell Start-Process -RedirectStandardError` 会让 powershell 一直挂着：`run.ps1` 要放后台跑（`… &`）。
- NSIS 卸载程序会把自己复制到临时目录再运行、主进程立刻返回，`uninstall.ps1` 已轮询等目录消失。
- 点击默认用 `ui.ps1`（UIA），只有拿不到控件时才用 `shot.ps1 -ClickX/-ClickY`（会移动鼠标、要求窗口在前台）；报告里写清用的哪种，真人点击未覆盖。
- 窗口管理器（如 komorebi）可能自己关掉新窗口，外壳表现为 exit 0 退出；复现不了就记下来，不要当成外壳缺陷。
- WSL 模式下 `wsl.exe --exec` 不加载登录 shell：员工页「在岗」若报「无法执行 hc」，是 hc 装在 `~/.local/bin` 而 serve 的 PATH 里没有它，属已知问题，不是本次改动引入。
- `%LOCALAPPDATA%\dev.herdrcrew.desktop\EBWebView` 是 WebView2 的缓存，可能是之前留下的，别误删用户的。
