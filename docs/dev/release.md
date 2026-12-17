# 发布手册

依据 [ADR 0012](../adr/0012-release-install-update.md) 和 PLAN §4.41。发布由用户本人在本机 WSL 终端执行：`make publish` 在推送任何东西之前停在闸门，要在终端里手打版本号才继续；脚本不会在无人值守时推送或上传。

首发版本 `0.1.0` 发布 Linux x86_64 CLI（musl 静态）和未签名的 Windows x64 安装包（内含同版 `crew.exe` 与 app）。不提供 Linux app 与 macOS 产物；Release 正文的「Missing platforms」只列 macOS 的两个 CLI（Linux app 本来就不在发布计划里，不列）。

## 准备

1. 在 x86_64 的 WSL2 Ubuntu 中构建，启用 Windows interop（`cmd.exe`、`powershell.exe` 能从 WSL 执行；`win-test` 和 `crew.exe --version` 校验靠它）。准备 Rust（rustup、cargo、rustfmt、clippy）、Node ≥ 22.12、pnpm 10、Git、GitHub CLI（`gh`）、Make、Python 3 与常用工具（`curl`、`sha256sum`、`readelf`、`flock`）。Windows 安装包需要 MinGW-w64 和 NSIS 3（也可用 `MAKENSIS` 指定，或让打包脚本经 `apt-get download` 取 NSIS），Linux 桌面外壳检查需要 GTK 3 与 WebKitGTK 4.1 开发库。Ubuntu 上：

   ```bash
   sudo apt install build-essential pkg-config binutils curl git python3 mingw-w64 nsis \
     libgtk-3-dev libwebkit2gtk-4.1-dev libayatana-appindicator3-dev librsvg2-dev
   rustup component add rustfmt clippy
   rustup target add x86_64-unknown-linux-musl x86_64-pc-windows-gnu
   ```

2. 磁盘：`df -h / /mnt/c` 与 `make disk-guard`。WSL 根文件系统、共享 cargo target 所在的盘、Windows C: 各要 ≥ 20 GiB 可用（护栏阈值不要调低）；清过编译缓存后第一次构建是全量编译。
3. 内容：面向用户的变更写进 `CHANGELOG.md` 的 `## [Unreleased]`（非空、≤ 16 KiB；它就是 GitHub Release 正文和 app 里的更新日志，同一节里的条目之间不要留空行，否则会被渲染成两个列表）。同步中英文 README，跑 `make i18n-release-check`。版本号由脚本改，不要手改。
4. 主仓库：要发布的提交都已在 `main`；`git status --porcelain` 无输出（**包括未跟踪文件**，脚本据此拒绝）；Git 提交者身份已配置；当前账户能推送 `origin`。
5. 干跑：在与目标 `main` 同一提交的干净工作树上跑 `make dist V=0.1.0`。在 WSL 里它依次执行 `check-all`（含 `install-test-win`）、`i18n-release-check`、原生 Windows 的 `win-test`、打包与校验；不在 WSL 时 `check-all` 换成不含 `install-test-win` 的 `check-release-native` 并跳过 `win-test`，摘要里记 `install-test-win: not run (not WSL)` 与 `win-test: not run (not WSL)`。最后撤销临时版本提交与 tag。产物在 `~/.cache/cargo-target/crew-rs/release-dist/0.1.0-dry-run/`（设了 `CARGO_TARGET_DIR` 时以脚本打印的为准），带 `DRY-RUN` 标记，不能拿去发布。确认：退出码 0、HEAD 与跑之前相同、`git tag --list v0.1.0` 无输出。正式发布会重新构建。
6. 真机验收（首发前一次，之后每个影响安装 / 更新的版本也要做）：再跑 `make dist V=0.1.1` 作升级目标，检查其 `crew-release.json` 的 `notes`。按 ADR 0012 §7 在 Windows 可读的临时目录搭本地发布源：两版产物分别放 `download/v0.1.0/`、`download/v0.1.1/`，要测的最新版放 `latest/download/`；WSL 用 `CREW_RELEASES_URL=file:///mnt/c/…`，Windows 用 `CREW_RELEASES_URL=file:///C:/…`。逐项验：一行安装、sha 不符 / 不可达拒绝、app 内更新（WebView2 里的更新日志与外链）、两侧 CLI 更新、WSL 两侧一起升级、setup 失败回滚、卸载；验完 `make install` 装回 `main`，恢复 `app.toml`。

### 已知问题：`win-test` 偶发挂起

`make dist` / `make publish` 的 `win-test` 阶段曾两次停在 `serve_api` 测试二进制不结束（stdin 是终端时；同一二进制单独跑 21 项全过）。stdin 接 `/dev/null` 重跑两次都通过。修好之前，发布命令按下面写成 `make publish V=0.1.0 </dev/null`：闸门只从 `/dev/tty` 读版本号，不受影响。若某个测试二进制超过 5 分钟无输出，按 Ctrl-C（准备阶段的中断会自动撤销本地版本提交与 tag），用 `ps` 找出挂住的 `*.exe` 与 Windows 上残留的 `fake-hc` 进程按 PID 结束，再重跑。

## 发布 0.1.0

1. 前置检查。在 GitHub 仓库设置里把 `singlebase-us/crew` 改为公开（安装脚本匿名下载，私有仓库会 404，脚本也会拒绝）。`main` 必须与 `origin/main` 是同一提交：本地只领先时由你本人 `git push origin main`；落后或分叉时先合并。然后在主仓库根逐条确认：

   ```bash
   gh auth status                                                   # 已登录、有推送权限的账户
   gh repo view singlebase-us/crew --json visibility --jq .visibility   # PUBLIC
   git branch --show-current                                        # main
   git fetch origin main && git rev-parse main origin/main          # 两行相同
   git status --porcelain                                           # 无输出（含未跟踪文件）
   git tag --list v0.1.0                                            # 无输出
   git ls-remote --tags origin refs/tags/v0.1.0                     # 无输出
   make disk-guard                                                  # exit 0
   ```

2. 在交互式 WSL 终端里运行：

   ```bash
   make publish V=0.1.0 </dev/null
   ```

   它重新跑完检查、构建、校验并打印摘要（检查结果、将推送的提交、资产名与 SHA-256、缺失平台）。核对无误后在提示处手打 `0.1.0`；打别的或直接回车即取消、什么都不推。确认后脚本依次：推送 `main`（含版本提交）、推送 tag `v0.1.0`、建草稿 Release、上传资产并回读核对、公开为 Latest、从匿名地址回读 `sha256.sum`。
3. 在 GitHub 上核对：
   - Releases 页 `v0.1.0` 已公开、标记为 Latest；标题 `crew 0.1.0`；正文是 CHANGELOG 的这一节，另有 Install 与 Missing platforms（macOS aarch64 / x86_64 CLI）两节。
   - 资产正好 6 个：`crew-0.1.0-x86_64-unknown-linux-musl.tar.gz`、`crew-0.1.0-x64-setup.exe`、`install.sh`、`install.ps1`、`crew-release.json`、`sha256.sum`。
   - tag `v0.1.0` 指向 `main` 上的版本提交 `chore(release): v0.1.0`（只改 `CHANGELOG.md`、`Cargo.toml`、`Cargo.lock`、`desktop/Cargo.toml`、`desktop/tauri.conf.json`）。
   - 匿名回读与本地一致：

     ```bash
     curl -fsSL https://github.com/singlebase-us/crew/releases/latest/download/sha256.sum \
       | diff - ~/.cache/cargo-target/crew-rs/release-dist/0.1.0/sha256.sum && echo same
     ```

     或把全部资产下载到同一目录跑 `sha256sum -c sha256.sum`，每项 `OK`。
4. 匿名一行安装：在**新的** x86_64 Linux / WSL 发行版和**新的** Windows 用户上分别执行（不要设 `CREW_RELEASES_URL`、`CREW_INSTALL_DIR`）：

   ```bash
   curl -fsSL https://github.com/singlebase-us/crew/releases/latest/download/install.sh | sh
   ```

   ```powershell
   powershell -ExecutionPolicy Bypass -c "irm https://github.com/singlebase-us/crew/releases/latest/download/install.ps1 | iex"
   ```

   重开终端，`crew --version` 输出 `crew 0.1.0`；安装位置 Linux 为 `~/.local/bin/crew`，Windows 为 `%LOCALAPPDATA%\Programs\crew\crew.exe`。Windows 再从开始菜单启动 app，选「本机」，确认 WebView2 打开员工界面。没装 hc 时安装脚本只提示，不替用户装。

## 中断与回滚

- 准备阶段（闸门之前）失败或按 Ctrl-C：脚本撤销本地版本提交与 tag；再核对 HEAD、工作区与 `git tag --list v0.1.0`。
- 闸门处取消：本地版本提交、tag 与产物保留。`scripts/release.sh --resume 0.1.0` 复核产物后再进闸门；`scripts/release.sh --abort 0.1.0` 撤销（tag 已在 origin 时拒绝）。
- 推送开始后中断：先看 GitHub 上 main、tag、Release 各到了哪一步，再 `scripts/release.sh --resume 0.1.0`，已完成的步骤会跳过。已推送的 tag 永不删除、不移动。
- 公开后发现问题：`gh release edit v0.1.0 --draft=true -R singlebase-us/crew` 把它改回草稿（`latest/download/` 随之失效，一行安装暂停），修好后发补丁版 `0.1.1`；不要重用 tag。已有旧版时，用户可用 `crew update --version <旧版本>` 回退 CLI；Windows 用旧版 Release 的 `install.ps1 -Version <旧版本>` 同时回退 app 与 CLI，WSL 模式要两侧回退到 `api` 相同的版本。
