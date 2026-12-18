# ADR 0012：发布、一键安装与自更新（本机构建、人工闸门、复用安装脚本）

- 状态：**已接受（2026-12-14）**。出处：用户 2026-12-14 与 Commander 的问答，经 Commander（shell-5）hc 转达——「Q1 选 MIT；Q2 app 启动时查一次、之后每 24 小时查一次，只显示入口，CLI 不自动查；Q6 自更新做完后发 0.1.0；Q3、Q4、Q5、Q7、Q8 都按你的推荐」。逐条见第 8 节；同时授权架构师把附录 A 写进 DESIGN（第 39 条，第 15、16 条补句）。`LICENSE` 文件由 #460 加。
- 编号：ADR 0012、PLAN §4.41、DESIGN 第 39 条（2026-12-14 按附录 A 写入）。2026-12-14 在 main 956b8bb 上取的下一个空号；本地全部分支里都没有 0012、§4.41；DESIGN 第 38 条已被 ADR 0011 占用。
- 需求（用户 2026-12-14 原话，经 Commander 转达）：「添加release发布脚本bash，执行bash后会发布三个平台windows，macos，linux的产物。发布由人工执行，在没有人工同意之前，不允许推送到github。添加自更新机制，参考kanzo。添加一键installer，参考kanzo。以上的所有任务，由于没有macos实际环境，则macos尽力而为」。同日问答：仓库改为公开（用户本人改）；**不做 GitHub Actions，所有产物在本机（WSL）构建，人工同意后由脚本上传到 GitHub Release**。
- 增补（2026-12-14，用户）：清单带这一版的更新日志正文 `notes`，app 里直接显示（不只是链接），跨版本更新只显示最新一版；见 §3.2、§3.3、§3.4、§3.6、第 8 节 Q9（看板 crew-rs#476）。
- 看板：父卡 crew-rs#459；本设计 #458；实现 #460–#464（拆分调整见第 6.2 节）。
- 参考：Kanzo（`/home/p3g4s/kanzo/kanzo`，ea030bf）的 `dist-workspace.toml`、`src/update.rs`、`src/app.js` 的 update 部分、README「Install」。
- 关联：DESIGN 第 1、14、15、16、21、36 条；PLAN §1（层号、`SPAWN_ALLOWED`）、§2（依赖与工具）、§4.12（外壳、安装包）、§4.31.3（`API_LEVEL`）、§4.37（hc 安装：curl 读清单、`Job`）；ADR 0003、0007。
- 本文与 PLAN §4.41 写的测试名都是**还没实现**的短名，实现时改成完整写法（`arch_tests::plan_test_names_exist_in_code` 只查带 `模块::` 或 `文件::` 前缀的名字）。

## 1. 问题与约束

### 1.1 现状（2026-12-14 在 main 956b8bb 上核对）

- 版本号写在三处，都是 `0.0.1`：`Cargo.toml`、`desktop/Cargo.toml`、`desktop/tauri.conf.json`。没打过 tag，没有 `CHANGELOG.md`，GitHub 仓库 `singlebase-us/crew` 是 private、没有 release。
- **没有 `LICENSE` 文件**：两个 `Cargo.toml` 写 `license = "MIT"`，NSIS 写 `LegalCopyright "MIT"`，README 的「许可证」一节写「待定」。Rust 依赖的许可证原文没有随产物分发（前端有 `web/LICENSES.txt`）。用户 2026-12-14 定为 MIT（第 8 节 Q1），`LICENSE` 由 #460 加。
- 构建入口：`make release` 只编 host 的 `crew`；`make desktop-installer`（`scripts/desktop-installer.sh`）在 WSL 里用 `x86_64-pc-windows-gnu` + mingw 交叉编译 `crew.exe`、`crew-desktop.exe`，makensis 打成 `crew-<版本>-x64-setup.exe`（5.9 MB，2026-12-11 本机产物）。
- 安装入口：`make install-linux` = `cargo install --path . --locked --force`，装到 `${CARGO_INSTALL_ROOT:-${CARGO_HOME:-~/.cargo}}/bin/crew`；NSIS 按用户装到 `%LOCALAPPDATA%\Programs\crew\`（`crew-desktop.exe`、`crew.exe`、`WebView2Loader.dll`、`uninstall.exe`），任一 exe 在运行就拒绝（`FileOpen … a` 失败即「在运行」），不杀进程，支持 `/S`，**不改 PATH**。
- app 有两种运行位置（PLAN §4.12）：本机模式用安装包自带的 `crew.exe`；WSL 模式在发行版里找 Linux 的 `crew`（登录 shell 的 `command -v crew`，再 `~/.cargo/bin/crew`、`~/.local/bin/crew`、`/usr/local/bin/crew`、`/usr/bin/crew`）。**WSL 模式下 app 和 crew 是分开装的两份**，hello 的 `api` 与外壳的 `EXPECTED_API` 不等就进失败屏（§4.31.3，现为 8）。hello 和 `get_desktop` 已经带 serve 的 `build.version`、`build.commit`。
- 先例：§4.37 / ADR 0007 已经让 `crew serve` 用 **PATH 上的 `curl`（Windows 用 `%SystemRoot%\System32\curl.exe`）** 读 `latest.json`、在后台 `Job` 里跑安装脚本（setsid、输出写临时文件、10 分钟期限、凭据行隐藏、`topic: "hc"` 事件）。主 crate 不引入 HTTP 客户端。
- 本机工具（实测）：`gh` 2.106.1、`x86_64-w64-mingw32-gcc`、webkit2gtk-4.1 开发包都在；`zig`、`cargo-zigbuild`、`cargo-dist`、`clang`、`osxcross`、`makensis` 不在（makensis 由脚本 `apt-get download` 解包）；rustup 只装了 `x86_64-unknown-linux-gnu` 与 `x86_64-pc-windows-gnu`。本机 glibc 2.39。网络下载约 75 KB/s（ziglang.org、static.rust-lang.org 实测）。

### 1.2 受影响的人

- 用户（发布人）：手动执行发布、在闸门处确认。
- 最终用户：用一行命令安装；之后在 app 或命令行里更新。
- WSL 模式的 app 用户：Windows 上的 app 与发行版里的 crew 要一起升，否则 `api` 不等进失败屏。
- 员工：正在跑的 `crew mcp`、`crew serve` 进程在升级时不能坏。

### 1.3 不能动的约束

- 没有人工同意，不推送到 GitHub（不 push、不建 tag / release）。不写 CI workflow。
- 主 crate 不引入异步运行时；新增 crate 先写 PLAN §2（AGENTS.md「依赖」）。
- DESIGN 第 15 条：外壳负责「窗口、托盘、更新、选运行位置」，只搬运页面与 serve 之间的内容，不依赖库 crate，不调用 hc，不读写 `~/.crew`。
- 受管写入只经 `infra/fsutil.rs`；起子进程的文件登记在 `arch_tests::SPAWN_ALLOWED`（PLAN §1）。
- Rust 的用户可见文字只写英文（DESIGN 第 21 条）。
- `cargo test` 不联网（AGENTS.md「测试」）；联调脚本只动自己建的临时目录。
- 编译走 make 目标、共用 target 与构建锁（AGENTS.md「构建与磁盘」）。
- NSIS 的 `VIProductVersion "${VERSION}.0"` 只收四段纯数字：**版本号只能是 `x.y.z` 三段数字**，不能带预发布后缀。

## 2. 方案对比

### 2.1 打包与清单：cargo-dist，还是 bash + make + 自写安装脚本（主决定）

| 方案 | 做法 | 代价 | 风险 | 回滚难度 |
|---|---|---|---|---|
| 什么都不改 | 手动 `make desktop-installer`、手动 `gh release upload` | 无 | 没有一键安装与自更新；每次漏传、传错平台全靠人 | — |
| A. cargo-dist 本机跑 | `dist build` 出 CLI 压缩包、`install.sh` / `install.ps1`、`dist-manifest.json`；我们的脚本负责闸门和上传 | 多一个钉版本的外部程序与 `dist-workspace.toml`；app（NSIS）照旧自己打 | dist 的安装脚本只装 CLI，装到 `CARGO_HOME/bin`：Windows 上会出现第二份 `crew.exe`（另一份在 app 目录），两份分别更新、版本可以不一致；Windows 目标默认 msvc，本机交叉要 `cargo-xwin`（下载 MSVC CRT / SDK，要接受微软许可，PLAN §2 已因此不选）；dist 的交叉编译与 windows-gnu 支持本文**未实测** | 中：清单格式、安装位置一旦发出去，已装的用户按它更新 |
| **B. bash + make + 自写安装脚本（选定）** | `scripts/release.sh` 调现有 make 目标构建；自写 `install.sh`（约 150 行）、`install.ps1`（约 150 行）；自定清单 `crew-release.json` + `sha256.sum` | 两个安装脚本要自己写、自己测 | 自写脚本的边角（PATH、权限、代理）要靠测试与真机清单补 | 低：清单带 `schema`，脚本按版本随 release 发 |

没有 CI 之后，cargo-dist 剩下的价值是**生成安装脚本和清单**。但 crew 的 Windows 产物是 app 安装包（`crew.exe` 跟着 app 走），dist 的安装脚本覆盖不到；为它多维护一份 dist 配置、再让 Windows 出现两份 `crew.exe`，不值。选 B。

### 2.2 Linux 的 target

| 方案 | 代价 | 风险 |
|---|---|---|
| `x86_64-unknown-linux-gnu`（本机直接编） | 无 | 在 glibc 2.39 上编出的二进制要求运行机器的 glibc 不低于链接到的符号版本，Ubuntu 22.04（2.35）、Debian 12（2.36）可能跑不起来 |
| `x86_64-unknown-linux-gnu.2.17`（cargo-zigbuild） | 要装 zig | 依赖 zig 版本；动态链接 glibc |
| **`x86_64-unknown-linux-musl`（选定）** | `rustup target add`；主 crate 的 normal 依赖里没有要 C 编译的 crate（`cargo tree` 只有纯 Rust 的 `libc`） | musl 的分配器比 glibc 慢；crew 是短命令与低并发的 serve，不敏感。附录 B 记实测 |

crew 自己不做 DNS、TLS（下载都交给 `curl`），静态链接没有 NSS 问题。

### 2.3 Windows 的 target

继续用 `x86_64-pc-windows-gnu` + mingw（D1 起一直这样编、在 Windows 上实测过）。换 `x86_64-pc-windows-msvc` 要 `cargo-xwin` 和微软许可（PLAN §2「安装包工具」已写不选的理由），本轮不换。

### 2.4 macOS（尽力而为）

| 方案 | 要什么 | 能出什么 | 风险 |
|---|---|---|---|
| 不出 | 无 | 无 | macOS 用户只能从源码装 |
| **cargo-zigbuild（选定，可选步骤；本轮不放 SDK，实际跳过）** | zig + cargo-zigbuild + rust-std；主 crate 在 macOS 上要链 CoreFoundation / CoreServices（`chrono` → `iana-time-zone` → `core-foundation-sys`，`notify` → `objc2-core-foundation`），zig 不带这些 framework，要么有 macOS SDK（`SDKROOT`），要么链接失败（附录 B 实测） | CLI：`aarch64-apple-darwin`、`x86_64-apple-darwin` 压缩包 | **macOS SDK 只能从 Xcode 里取，Xcode 许可只允许在 Apple 品牌的电脑上使用**，在 WSL 里用它构建有许可问题，用户 2026-12-14 定本轮不放 SDK（第 8 节 Q3）；没有真机，产物没跑过 |
| osxcross | 同样要 macOS SDK，另要 clang、cctools 移植，构建 osxcross 本身 | 同上 | 比 zig 多一套要自己编的工具链 |
| macOS app（Tauri） | 本机要 macOS 上的 WebKit 与 Xcode 工具链、签名、公证 | — | 本机做不出来：**本轮不出 macOS app** |

发布脚本把 macOS 当可选步骤：工具或 SDK 不全就跳过，但跳过的平台写进清单的 `missing`、release notes 和闸门摘要，摘要里每次都单独一行大写 `MISSING`（第 3.4 节）。

### 2.5 CLI 自更新：谁下载、谁替换

| 方案 | 做法 | 代价 | 风险 |
|---|---|---|---|
| 不做 | 只提示「重新跑安装命令」 | 无 | 不满足需求 |
| **A. 复用安装脚本（选定，同 Kanzo）** | crew 用 `curl` 下载**目标版本**的 `install.sh` / `install.ps1`，带 `--dir <当前程序所在目录>` 运行；下载、校验 sha256、解包、替换都在脚本里 | 无新依赖；一键安装与自更新是同一条代码路径，测一份 | 脚本失败时 crew 只能看退出码和输出；靠「装完重跑 `<exe> --version`」核对 |
| B. Rust 自己下载、校验、解包 | `curl` 下载压缩包；Rust 里算 sha256、解 tar.gz / 跑 setup.exe | 要加 `sha2`、`flate2`、`tar`（或手写 sha256 与 gzip 解码） | 两条安装路径，安装脚本修了 bug、Rust 这边不一定跟上 |

### 2.6 crew app 怎么更新

| 方案 | 做法 | 代价 | 风险 | 回滚难度 |
|---|---|---|---|---|
| 不做 | 页面只说「有新版本」并给下载链接 | 无 | 用户手动下载 setup.exe，浏览器下载的未签名 exe 触发 SmartScreen | — |
| A. `tauri-plugin-updater` | 外壳加插件；release 多传 Tauri 格式的 `latest.json` 与签名 | 新依赖（带 HTTP 客户端、签名校验）；要一对 ed25519 更新密钥，私钥由用户保管、丢了就再也推不了更新给已装的用户 | 插件按它自己的方式跑 NSIS（结束 app 再装），**员工的 `crew.exe mcp` 还开着时我们的 NSIS 会拒绝**，仍要改 NSIS；只覆盖 Windows（我们不出 AppImage / macOS app） | 难：公钥编进已发出的 app，换钥匙要再发一次 |
| **B. 外壳跑 `install.ps1`（选定）** | 页面调外壳的新命令 `update_app(version)`；外壳用 System32 的 `curl.exe` 下载该版本的 `install.ps1`，脱离地运行（`-WaitPid <外壳 pid> -Relaunch`），然后自己退出；脚本校验 sha256、把运行中的 exe 改名、`setup.exe /S`、重开 app | 外壳多一个 IPC 命令和一次起进程（约 80 行，`desktop/src/update.rs`） | 完整性只靠 HTTPS + 同一 release 里的 sha256（GitHub 账号被盗时攻击者可以同时换产物和清单）；更新失败时外壳已退出，靠脚本弹框说明 | 低：不加密钥、不加依赖；以后要签名时在清单里加签名字段 |

选 B：DESIGN 第 15 条本来就把「更新」给了外壳；外壳只校验版本号格式、下载并运行脚本，不解析清单（清单由 serve 解析、页面比版本）。签名（minisign / Authenticode）列为以后（第 8 节 Q5）。

### 2.7 发布清单

| 方案 | 说明 | 不选的理由 |
|---|---|---|
| cargo-dist 的 `dist-manifest.json` | 字段多、按 dist 的 app / artifact 模型组织 | 第 2.1 节不用 dist；自己生成它的格式没有意义 |
| 只有 `sha256.sum` | `sha256sum` 格式，sh 能直接读 | 程序还要知道版本、`api_level`、缺了哪些平台 |
| **`crew-release.json` + `sha256.sum`（选定）** | JSON 给 crew 与 `install.ps1`（`ConvertFrom-Json`）读；`sha256.sum` 给 `install.sh` 与人读（POSIX sh 不解析 JSON）。两者由发布脚本从同一份文件表生成，发布前互相核对 | — |

### 2.8 自动检查新版本

hc 那边用户定的是「不自动检查」（DESIGN 第 36 条，只管 hc）。crew 自己：**用户 2026-12-14 定为 app 启动时查一次、之后每 24 小时查一次，只显示入口、从不自动安装；CLI 从不自己查**（第 8 节 Q2）。

## 3. 选定方案

### 3.1 总览

```mermaid
flowchart LR
  R["scripts/release.sh<br/>本机构建 · 闸门"] -->|手打版本号后上传| G[("GitHub Release<br/>产物 · sha256.sum · crew-release.json")]
  S["install.sh / install.ps1"] -->|读清单、校验 sha256| G
  U["crew update"] -->|curl 读清单| G
  U -->|跑目标版本的安装脚本| S
  P["页面"] -->|/api/update*| V["crew serve"]
  V --> U
  P -->|update_app| D["外壳"]
  D -->|跑 install.ps1| S
```

### 3.2 产物矩阵

| 平台 | 文件 | target | 内容 | 本轮 |
|---|---|---|---|---|
| Linux x86_64 | `crew-<v>-x86_64-unknown-linux-musl.tar.gz` | `x86_64-unknown-linux-musl` | 目录 `crew-<v>-x86_64-unknown-linux-musl/`：`crew`、`LICENSE`、`THIRD-PARTY-LICENSES.txt` | 出 |
| Windows x64 | `crew-<v>-x64-setup.exe`（沿用现名） | `x86_64-pc-windows-gnu` | app + 同版本 `crew.exe` + `WebView2Loader.dll`；许可证文件装进安装目录 | 出 |
| macOS arm64 | `crew-<v>-aarch64-apple-darwin.tar.gz` | `aarch64-apple-darwin` | 同 Linux | 本轮不出（Q3：不放 SDK）；`make dist-macos` 照写，缺 SDK 报 `MISSING` |
| macOS x86_64 | `crew-<v>-x86_64-apple-darwin.tar.gz` | `x86_64-apple-darwin` | 同 Linux | 同上 |
| Linux app、macOS app | — | — | — | 不出（Q4） |
| 共用 | `install.sh`、`install.ps1`、`sha256.sum`、`crew-release.json` | — | 安装脚本按版本随 release 发 | 出 |

- 产物只放仓库外：`$CARGO_TARGET_DIR/release-dist/<v>/`（干跑是 `release-dist/<v>-dry-run/`，里面多一个 `DRY-RUN` 文件，`--resume` 见到它就拒绝）。
- 发布构建带 `CREW_BUILD_CHANNEL=release`（编译期 `option_env!`）。没有它的构建（`make cli`、`make install-linux`、`make install-windows`）是「源码构建」，`crew update` 与 `update_app` 不替换它（第 3.6 节）。
- `LICENSE`（MIT，Q1）由 #460 加进仓库；`THIRD-PARTY-LICENSES.txt` 由 #460 生成（Rust 依赖用 `cargo metadata` 列出、拷贝各 crate 的许可证文件，同 `web/LICENSES.txt` 的做法，不新增工具）。

**`crew-release.json`（schema 1）**：

```json
{
  "schema": 1,
  "name": "crew",
  "version": "0.1.0",
  "tag": "v0.1.0",
  "commit": "956b8bb",
  "date": "2026-12-20",
  "api_level": 9,
  "notes_url": "https://github.com/singlebase-us/crew/releases/tag/v0.1.0",
  "notes": "### Added\n\n- crew is released under the MIT license.",
  "assets": [
    { "name": "crew-0.1.0-x86_64-unknown-linux-musl.tar.gz", "kind": "cli", "os": "linux", "arch": "x86_64",
      "target": "x86_64-unknown-linux-musl", "size": 3456789, "sha256": "<64 个十六进制小写>" },
    { "name": "crew-0.1.0-x64-setup.exe", "kind": "app", "os": "windows", "arch": "x86_64",
      "target": "x86_64-pc-windows-gnu", "size": 6200000, "sha256": "…" },
    { "name": "install.sh", "kind": "installer", "os": null, "arch": null, "target": null, "size": 5000, "sha256": "…" }
  ],
  "missing": [
    { "kind": "cli", "os": "macos", "arch": "aarch64", "reason": "no macOS SDK on the build machine" }
  ]
}
```

- `os` ∈ `linux | macos | windows`、`arch` ∈ `x86_64 | aarch64`（Rust `std::env::consts` 的写法）；`kind` ∈ `cli | app | installer`。
- 读的一方忽略不认识的字段；`schema` 不是自己认识的值就拒绝，hint 让用户用一行命令重装。
- `notes`（2026-12-14 增补，可选字符串）：这一版 `CHANGELOG.md` 小节的 Markdown 原文，不含 `## [x.y.z] - 日期` 标题行，含 `### Added` 等子标题与 `Upgrade notes`；首尾空行去掉、不带结尾换行。发布脚本给 GitHub Release 追加的「Install」「Missing platforms」两段**不进** `notes`（那是给 GitHub 页面看的，`notes.md` 才有）。上限 16 KiB（16384 字节，UTF-8），超了发布脚本在预检阶段拒绝并给 hint（CHANGELOG 这一节写太长，把细节留给 `notes_url`）。schema 仍为 1：只加可选字段。**旧版本兼容已核实**：`src/update/manifest.rs` 的 `Manifest` 没有 `deny_unknown_fields`，旧 crew 忽略 `notes`；`install.sh` 不解析 JSON（版本取自 `sha256.sum` 的文件名）；`install.ps1` 用 `ConvertFrom-Json` 只取用到的字段；外壳不解析清单。清单里没有 `notes`（旧版本发的清单）读作 `null`。
- `sha256.sum` 是 `sha256sum` 的标准格式（`<hex>  <文件名>`），列出除它自己以外的全部资产（含 `crew-release.json`）。
- 地址：最新版 `https://github.com/singlebase-us/crew/releases/latest/download/<资产>`，指定版本 `…/releases/download/v<v>/<资产>`。这是下载地址、不走 api.github.com，没有 API 限额；仓库是 private 时一律 404（第 5 节）。测试与镜像可用 `CREW_RELEASES_URL` 换掉 `https://github.com/singlebase-us/crew/releases` 这一整段（只认 `https://`、`file://`），其下布局不变：`<URL>/latest/download/<资产>`、`<URL>/download/v<版本>/<资产>`；`release-dist/<v>/` 是平铺目录，当本地 release 用时要先搭出这两层（2026-12-14 #461 评审补）。

### 3.3 版本号、tag、CHANGELOG

- 版本：`x.y.z` 三段数字，0.x 阶段按 semver 的 0.x 约定（不兼容改动升 minor）。第一个公开版本是 `0.1.0`，自更新（#462、#463）做完、真机验收过之后才发（Q6）。
- 三处同步：`Cargo.toml`、`desktop/Cargo.toml`、`desktop/tauri.conf.json`，加 `Cargo.lock` 里两个包的版本。新增 `arch_tests::release_versions_match`（三处相等），平时改错也当场失败。
- tag：`v<x.y.z>`，annotated，消息 `crew <x.y.z>`；不签名。发出去的 tag 不移动、不删除；发错了就发下一个补丁版本。
- `CHANGELOG.md`：仓库根，英文（同提交信息，面向英文社区），Keep a Changelog 格式：顶上 `## [Unreleased]`，下分 `Added` / `Changed` / `Fixed` / `Removed`，另有 `Upgrade notes`（数据格式变化、要重启员工、要同时更新 app 等）。发布脚本把 `[Unreleased]` 改成 `## [x.y.z] - YYYY-MM-DD` 并在上面补一个空的 `[Unreleased]`；`[Unreleased]` 是空的就拒绝发布（这条规则能失败）。这一节原文就是 GitHub Release 的说明，后面由脚本追加「Install」与「Missing platforms」两段；追加之前的这一节（去掉首尾空行）同时写进 `crew-release.json` 的 `notes`（§3.2），所以 app 与 `crew update --check` 显示的就是这段，不含安装说明。
- 谁写：合并功能分支时由 Commander 在 `[Unreleased]` 下加一行（写进 teamup 手册的合并步骤，#464）。

### 3.4 发布脚本 `scripts/release.sh`

入口：

```bash
make dist V=0.1.0      # = scripts/release.sh --dry-run 0.1.0：只准备，不进闸门；结束时撤销本地提交与 tag
make publish V=0.1.0   # = scripts/release.sh 0.1.0：准备 → 闸门 → 发布
scripts/release.sh --resume 0.1.0   # 不重新构建：核对已有产物与本地 tag，再进闸门 → 发布（闸门拒绝后、上传中断后用）
scripts/release.sh --abort 0.1.0    # 撤销还没推送的本地提交与 tag；tag 一旦推上去（含之后出现的草稿 release）就拒绝：③–⑥ 断掉只能 --resume
```

不带参数直接运行会进闸门（用户原话「执行 bash 后会发布」）；同意只能在闸门处手打，所以误运行也推不出去。判断与 git / gh 调用写在 `scripts/release/lib.sh`，`release.sh` 只解析参数、按阶段调用，测试直接 source lib.sh。

阶段（每一阶段开头打印 `== [n/9] <名字>`，失败时打印出了什么问题、下一步怎么做，退出码同 AGENTS.md：1 拒绝 / 校验失败、2 用法错误、3 外部命令失败）：

| # | 阶段 | 做什么 | 失败时 |
|---|---|---|---|
| 1 | 预检 | `[Unreleased]` 的正文（去掉首尾空行）不超过 16 KiB（`notes` 的上限，§3.2）；版本号是三段数字且大于最近的 `v*` tag；本地与远端都没有这个 tag（`git ls-remote --tags`，只读）；工作区干净；正式发布还要求在 `main` 上且 `git fetch` 后 `main == origin/main`、`gh auth status` 通过、`gh repo view --json visibility` 是 `PUBLIC`（private 时拒绝：安装脚本匿名下载会 404）；工具齐全（mingw、musl 的 rust-std、makensis 或能 `apt-get download`）；macOS 工具缺了只记 `missing`；磁盘护栏 | exit 1，什么都没改 |
| 2 | 升版本 | 改三处版本与 `Cargo.lock`、整理 `CHANGELOG.md`；`git diff --name-only` 必须正好是这 5 个文件；提交 `chore(release): v<v>`，打 annotated tag | 撤销（见下） |
| 3 | 检查 | WSL 里跑 `make check-all`（含 `install-test`、`release-test`、`install-test-win`）与 `make win-test`；不在 WSL 时改跑 `make check-release-native`（`check-all: check-release-native install-test-win`，从它派生）并跳过 `win-test`，摘要里写 `install-test-win: not run (not WSL)` 与 `win-test: not run (not WSL)`；`make i18n-release-check` 总是跑 | 撤销 |
| 4 | 构建 | `make dist-linux`（musl）、`make dist-windows`（包着 `scripts/desktop-installer.sh`：锁内先生成 Windows 版 `THIRD-PARTY-LICENSES.txt`，经环境变量 `CREW_INSTALLER_LICENSES` 交给脚本，与仓库根的 `LICENSE` 一起拷进 stage，由 `crew.nsi` 装进安装目录）、`make dist-macos`（可选），都带 `CREW_BUILD_CHANNEL=release`，走 make 的构建锁，编完在同一次加锁里把产物复制到 `$BIN_DIR/release/`（第 5 阶段只读这份副本） | 撤销 |
| 5 | 组装 | 压缩包、setup.exe、两个安装脚本、许可证文件拷进 `release-dist/<v>/`；生成 `sha256.sum`、`crew-release.json`（`notes` 取 CHANGELOG 本版小节原文）、`notes.md`（同一段原文再加「Install」「Missing platforms」；「Install」段的平台名按实际资产写：有 macOS CLI 包写 `Linux and macOS`，没有只写 `Linux`，与「Missing platforms」一致） | 撤销 |
| 6 | 校验 | `sha256sum -c`；清单与 `sha256.sum` 逐项一致；Linux 二进制静态链接（没有 `PT_INTERP`）且 `crew --version` 输出 `crew <v>`；WSL 里经 interop 跑 stage 的 `crew.exe --version`；macOS 产物是对应架构的 Mach-O、带 `LC_CODE_SIGNATURE`（arm64 必须有 ad-hoc 签名才能运行）；用 `file://` 把 `install.sh` 对 `release-dist/<v>/` 装进临时目录，装出的 `crew --version` 正确 | 撤销 |
| 7 | 摘要 | 打印将要推送的提交（`git log origin/main..HEAD`）、tag、release 标题、每个资产的大小与 sha256、跑过 / 没跑的检查，**缺的平台每个单独一行 `MISSING: macOS aarch64 CLI — <原因>`**，以及闸门之后会执行的全部命令原文 | — |
| 8 | 闸门 | 只从 `/dev/tty` 读：`Type the version (0.1.0) to publish, anything else cancels:`。干跑在这一步之前结束 | 打不开 `/dev/tty`（没有终端）或回答不等于版本号：exit 1，打印 `nothing was pushed`，保留本地提交、tag 与产物，并给出 `--resume` / `--abort` 两条命令 |
| 9 | 发布 | ① `git push origin main`（只快进）② `git push origin v<v>` ③ `gh release create v<v> --draft --verify-tag --title "crew <v>" --notes-file notes.md` ④ `gh release upload v<v> <全部资产> --clobber` ⑤ `gh release view v<v> --json assets` 的文件名、大小与清单一致，并用 `gh release download v<v> -p crew-release.json` 比对字节 ⑥ `gh release edit v<v> --draft=false --latest` ⑦ 从 `releases/latest/download/sha256.sum` 下载、与本地逐字节相同 | 见下表 |

「撤销」：只有 HEAD 仍是本次脚本做的那个提交时，`git tag -d v<v>` 再 `git reset --keep HEAD~1`（`--keep` 遇到冲突的本地改动会拒绝，不丢东西）；否则只打印这两条命令让人自己处理。产物留在 `release-dist/` 供排查。

发布阶段的失败与重来（`--resume` 每一步都先查现状，已经做过的跳过，所以可以反复跑）：

| 断在 | 远端状态 | 怎么办 |
|---|---|---|
| ① | 没变 | 非快进说明别人推过：`--abort`，合并后重跑 `make publish` |
| ② | main 有升版本提交、没有 tag | `--resume`（跳过 ①） |
| ③–⑥ | release 是**草稿**，`releases/latest` 仍指向上一版，安装脚本与自更新看不到它 | 只能 `--resume`（`--clobber` 重传）；`--abort` 此时已拒绝，因为 tag 已在远端、草稿只会在 tag 推上去之后才建 |
| ⑦ | 已公开 | 查 CDN 缓存；内容确实不对就 `gh release edit v<v> --draft=true` 藏起来（`latest` 回到上一版），修好后发下一个补丁版本 |

为什么先推 main 再推 tag：`gh release create --verify-tag` 要求 tag 已在远端，tag 指向的提交要在 main 上可达。为什么先建草稿再公开：上传一半时没人能装到半套产物。

### 3.5 一键安装脚本（仓库 `install/install.sh`、`install/install.ps1`，随 release 发）

```sh
curl -fsSL https://github.com/singlebase-us/crew/releases/latest/download/install.sh | sh
```
```powershell
powershell -ExecutionPolicy Bypass -c "irm https://github.com/singlebase-us/crew/releases/latest/download/install.ps1 | iex"
```

**`install.sh`（Linux、macOS）**

- 参数：`--version <x.y.z>`（缺省最新）、`--dir <目录>`、`--quiet`；环境 `CREW_INSTALL_DIR`、`CREW_RELEASES_URL`。
- 安装目录：`--dir` > `CREW_INSTALL_DIR` > **PATH 上已有的 crew 所在目录**（`crew --version` 以 `crew ` 开头、目录可写时原地升级）> 缺省目录 `~/.local/bin`（Q7）。
- 步骤：`uname -s` / `uname -m` 定 `os`、`arch`（`arm64` 记作 `aarch64`），不支持就列出支持的组合退出；下载 `sha256.sum`，找 `crew-<v>-<target>.tar.gz` 那一行（最新版的版本号从文件名取，sh 不解析 JSON）；这个平台在本版缺席时报错并给从源码装的命令；下载到 `mktemp -d`，用 `sha256sum`（macOS 用 `shasum -a 256`）校验，不符就删掉临时目录、exit 1、目标不动；解包后拷到 `<dir>/.crew.new.$$`、`chmod 755`、`mv -f` 到 `<dir>/crew`（同目录 rename 是原子的；正在跑的 crew 继续用旧 inode）；跑 `<dir>/crew --version` 核对。
- 不改 shell 配置：`<dir>` 不在 PATH 上时打印一行加 PATH 的写法；PATH 上排在前面的是另一个 crew 时打印警告和它的路径。
- 不装 hc：找不到 `hc`（PATH 与 `~/.local/bin`）时打印 hc 的安装命令；crew app 也会提示安装（DESIGN 第 36 条）。
- 错误格式：`crew-install: <问题>` + `hint: <下一步>`；1 = 校验失败 / 不支持，2 = 用法错误（install.ps1 同），3 = 下载或外部命令失败。

**`install.ps1`（Windows）**

- 参数：`-Version`、`-InstallDir`（缺省 `$env:LOCALAPPDATA\Programs\crew`，与 NSIS 一致）、`-NoModifyPath`、`-WaitPid <pid>`、`-Relaunch`、`-DryRun`。下载一律用 `%SystemRoot%\System32\curl.exe`（同 §4.37，Windows 10 1803 起自带）。
- 步骤：读 `crew-release.json`，取 `kind = app, os = windows, arch = x86_64`（ARM64 Windows 用 x64 仿真，打印一句）；下载 setup.exe 到 `%TEMP%` 下的新目录，用 .NET `SHA256` 校验（`Get-FileHash` 在 PowerShell 7 拉起 5.1 时会失败，同 hc 的 `install.ps1`）；有 `-WaitPid` 时最多等 60 秒让那个进程退出；删掉安装目录里删得掉的 `*.*.old`；载荷全部文件（`crew.exe`、`crew-desktop.exe`、`WebView2Loader.dll`）只要存在就一律改名为 `<名>.<旧版本>.old`（旧版本取自 `crew-desktop.exe` 的 FileVersion，`crew.exe` 没有版本资源；读不到写 `old`），不论是否在运行（Kanzo 的做法，运行中的 exe 与已加载的 dll 可以改名、不能覆盖；全部改名也让它们成为回滚用的备份，否则 setup 中途失败会留下新旧混装；NSIS 的「在运行就拒绝」因此不再挡住，但我们仍不结束任何进程）；运行 `setup.exe /S /D=<安装目录>`；任何一步失败就把改名的文件全部改回去，成功后删掉能删的 `.old`；核对 `<安装目录>\crew.exe --version`。
- PATH：安装目录不在注册表的用户 PATH 里时加进去并广播 `WM_SETTINGCHANGE`（同 hc 的 `install.ps1`；`-NoModifyPath` 不加）。已经开着的终端要重开才看得到。
- `-Relaunch`：结束后启动 `crew-desktop.exe`（成功是新版，失败是改回来的旧版）；失败时先弹一个消息框说明原因与日志路径（`%TEMP%\crew-update-<时间>.log`），因为发起更新的外壳此时已经退出。
- NSIS 同步改一处：卸载时 `Delete "$INSTDIR\*.*.old"`，否则 `RMDir` 删不掉安装目录。

### 3.6 CLI：`crew update [--check] [--json] [--version <x.y.z>]`

| 用法 | 行为 | 退出码 |
|---|---|---|
| `crew update --check` | 读清单，比较 `CARGO_PKG_VERSION`；stdout 一行：`crew 0.1.0 is up to date` 或 `crew 0.2.0 is available (you have 0.1.0); run crew update`；源码构建再加一行原因；有新版且 `notes` 非空时，再空一行打印 `notes`（除换行、制表符外的控制字符先去掉：清单来自网络，ESC / OSC 序列到终端会生效；`--json` 与 serve 原样）；没有新版不打印 | 0（有没有新版都是 0，看 `--json` 的 `newer`）；网络或清单错误 3；清单 `schema` 不认识 1 |
| `crew update` | 已是最新：同上，exit 0。否则先判断能不能替换（下面的「替换条件」），能就下载 `v<最新>` 的安装脚本到私有临时文件（`fsutil::create_private_temp_in`），带 `--dir <当前程序所在目录>` 运行（输出接到 crew 的 stderr），期限 10 分钟；装完跑 `<exe> --version` 必须是新版本；stdout `updated crew 0.1.0 → 0.2.0 (<exe>)`，stderr 提示「已经在跑的 `crew serve` / `crew mcp` 重启后才是新版」 | 0；不能替换 1（带 hint）；下载、脚本失败、装完版本没变 3 |
| `--version <x.y.z>` | 装指定版本（可以降级，属于用户明确指定）；不带时取最新 | 同上；格式不对 2 |
| `--json` | `--check` 时输出 `UpdateCheck`；更新时输出 `UpdateResult` | 同上 |

`UpdateCheck`：`{"current", "latest", "newer", "build": "release|source", "exe", "updatable", "problem": null|{error,hint}, "notes_url", "notes": null|string, "api_level", "asset": null|{name,size}}`。`notes` 来自清单的 `notes`（§3.2），清单没有就是 `null`；它是**最新版**那一版的日志，跨版本更新时不累积中间版本（用户 2026-12-14 定，Q9）。`UpdateResult`：`{"from", "to", "exe", "problem": null|{error,hint}}`（`problem` 成功时可以是警告）。

**替换条件**（纯函数 `update::plan(os, exe, build, dir_has) -> Plan`，平台与文件探测作参数，Linux 的 `cargo test` 也覆盖 Windows 分支）：

- 源码构建：不替换。error `this crew was built from source (commit <c>)`，hint `update it the way you built it (for example make install-linux), or switch to release builds with <一行安装命令>`。调试构建（`cfg(debug_assertions)`）可以用运行时环境变量 `CREW_BUILD_CHANNEL` 改，只给测试用；发布构建不读这个变量。
- unix：程序所在目录不可写就不替换，hint 给 `--dir` 重装的写法。
- Windows：只替换 app 安装目录里的 `crew.exe`（同目录有 `crew-desktop.exe` 与 `uninstall.exe`），装的是整个 app（`install.ps1`）；app 正在运行时脚本照常改名替换，结束时提示「重启 crew app 才是新版」。别处的 `crew.exe`（如 `cargo install`）不替换，hint 给 `install.ps1`。

### 3.7 serve 接口与 app

路由（走 `App::dispatch`，JSON 复用上一节的结构）：

| 路由 | 线程 | 回复 |
|---|---|---|
| `GET /api/update` | 读池（不联网） | 200 `UpdateView` = `{"build", "current", "exe", "updatable", "problem", "job": null|{"phase": "running|done|failed", "log": [...], "result": UpdateResult|null}}` |
| `GET /api/update/latest` | 读池（最长约 25 秒） | 200 `UpdateCheck`（同 `crew update --check --json`）；网络失败、清单坏 502 `{error, hint}` |
| `POST /api/update` | 写线程只做判断与启动，立即返回 | 202 `UpdateView`；body 必须是 `{}`；`updatable = false` 409 带 hint；已有任务 409；**本机模式（serve 自己就在 app 目录里）也是 409**，hint `this crew is part of crew app; update the app instead`，页面走 `update_app` |

- 任务用与 hc 安装同一个后台 `Job`（第 4 节：从 `src/hc/install/job.rs` 提到 `infra::job`），事件 `{"topic":"update"}`（§4.35.6「topic 只加不改」）。serve 不缓存检查结果；频率由页面定。
- 三条新路由按 §4.31.3「新增路由也升」把 `API_LEVEL` 升一号（以合并时主干的号为准，现在 8 → 9），`EXPECTED_API` 同一提交改。

外壳（`desktop/src/update.rs`，只在 Windows 上可用）：

- `get_desktop` 加两个回复字段：`appVersion`（外壳的 `CARGO_PKG_VERSION`）、`appUpdatable`（发布构建，且外壳所在目录有 `uninstall.exe`；Linux、macOS 恒为 `false`）。只加字段，IPC 不升版本。
- 新命令 `update_app({version})`：版本必须是三段数字；用 `%SystemRoot%\System32\curl.exe -fsSL --proto =https --max-time 60 <…/download/v<version>/install.ps1> -o <%TEMP%\crew-update-<pid>.ps1>` 下载；以只带 `CREATE_NO_WINDOW` 的创建标志、stdio 全接 null 启动（不带 `DETACHED_PROCESS`：Windows PowerShell 5.1 没有控制台时退出码 0 却不执行 `-File`，2026-12-14 真机验收实测；`powershell.exe` 不受外壳退出牵连，外壳进程所在的 job 没有 kill-on-close，所以不加 `CREATE_BREAKAWAY_FROM_JOB`）`<System32>\WindowsPowerShell\v1.0\powershell.exe -NoProfile -NonInteractive -ExecutionPolicy Bypass -File <ps1> -Version <v> -InstallDir <外壳所在目录> -WaitPid <外壳 pid> -Relaunch`；起来了就走托盘「退出」同一条路（停 serve、关窗口）。下载或启动失败时返回错误、外壳不退出。外壳不读清单、不比版本。外壳与 `install.ps1` 也认 `CREW_RELEASES_URL`（只认 `https://`、`file://`），给发布前的真机验收用本地产物（第 6.1 节）。
- `crew.json` capability 加 `update_app`；选择页不给。

页面（#463，界面先出 demo 给用户看）：

- 设置页「关于与更新」：显示 app 版本与 serve 的版本、位置；「检查更新」→ `GET /api/update/latest`。
- 检查时机（Q2）：拿到 serve（`ready`，及每次 `backend-restarted`）后查一次 `GET /api/update/latest`，之后每 24 小时一次；失败不提示、不重试，等下一次。
- 有新版时左栏底部一个不打扰的入口「Update to x」（Kanzo 的做法）；点了先确认「crew 会重启，员工终端不受影响」。
- 执行顺序（`web/src/shell/update.ts` 的纯函数决定）：
  - 本机模式：只调 `update_app(latest)`。
  - WSL 模式：先 `POST /api/update`（更新发行版里的 crew），等 `job` 成功，再 `update_app(latest)`（app 重启后拉起的就是新的 serve）。第一步失败就停下显示原因，不动 app。
  - 源码构建、`appUpdatable = false` 的一侧不给按钮，就地写原因（「built from source」）。WSL 模式两侧都能更新才给按钮：只升一侧会让 `api` 不等。
- 失败屏（`api` 不等）：外壳比 serve 旧且 `appUpdatable` 时多一个「Update crew app」按钮（`update_app(<serve 的 build.version>)`）；serve 比外壳旧时显示在发行版里运行 `crew update` 的命令（可复制）。

### 3.8 正在运行的进程

| 进程 | unix | Windows |
|---|---|---|
| `crew serve --stdio`（app 拉起的） | 替换后继续跑旧 inode；app 更新重启时换成新的。只更新了 CLI、app 没动时，下一次 serve 重启（W5 或重开 app）就是新版本；`api` 变了进失败屏，按钮见上 | 本机模式下它的 `crew.exe` 被改名、继续跑，app 重启后用新文件 |
| 员工的 `crew mcp` | 继续跑旧版本，直到员工的 agent 重启（不做 Kanzo 的「发现程序被换就 exec 新程序」，Q8） | 同左（改名后的旧文件） |
| `crew serve`（HTTP，测试与调试用） | 不处理 | 不处理 |

旧版本的进程与新版本同时读写 `~/.crew`：数据格式的改动本来就要先改 DESIGN / PLAN（AGENTS.md），并且要旧版能读新数据；做不到的版本在 CHANGELOG 的 `Upgrade notes` 里写「升级后重启全部员工」。

## 4. 模块边界与依赖方向

```mermaid
flowchart TD
  CLI["cli/update.rs（L4）"] --> UPD["update/（L2）"]
  SRV["serve 路由（L4）"] --> UPD
  HCI["hc/install（L2）"] --> JOB["infra::job（L0）"]
  HCI --> FET["infra::fetch（L0）"]
  UPD --> JOB
  UPD --> FET
  UPD --> FS["infra::fsutil（L0）"]
  DESK["desktop/update.rs"] -.起进程.-> PS["install.ps1"]
```

- 新顶层模块 `update/`，L2，只依赖 L0（登记进 `arch_tests::LAYERS`）：`manifest.rs`（解析与选资产）、`plan.rs`（替换条件）、`mod.rs`（检查、运行安装脚本、`UpdateView`）。它不依赖 `hc`。
- `infra::fetch`（新，L0）：唯一拼 `curl` argv 的地方（`-fsSL --proto =https --proto-redir =https --max-time N --max-filesize M`；`file://` 只在 `CREW_RELEASES_URL` 是 `file://` 时用 `--proto =file`），带期限与输出上限（走 `infra::proc`）。`hc::install::latest` 改用它。挡住的变化：下载方式（换 curl 参数、以后换 HTTP 库）只改一处。
- `infra::job`（从 `src/hc/install/job.rs` 与 `install.rs` 的 `spawn` / `kill_group` / `find_setsid` / `remove_stale_logs` 搬来，L0）：通用的「后台跑一个脚本、输出写私有临时文件、扫描凭据、节流通知、期限到了结束进程组」。挡住的变化：第二个用后台脚本的功能（本文）不用再抄一份进程组与 SIGPIPE 的处理。hc 的 argv、判定（`verdict`）留在 `hc::install`。
- `arch_tests::SPAWN_ALLOWED`：加 `infra/fetch.rs`、`infra/job.rs`，`hc/install.rs` 不再起进程后删掉它；`update/` 不直接起进程。
- 外壳：`desktop/src/update.rs`，不依赖主 crate，不读清单；页面判断在 `web/src/shell/update.ts`（纯函数）与 `web/src/api/update.ts`。
- 抽掉任一块：不要 app 更新就删外壳命令与页面按钮，CLI 照常；不要自更新就删 `update/`，安装脚本照常。会一起改的只有「清单格式」：发布脚本（写）、两个安装脚本与 `update::manifest`（读），靠 `schema` 与第 7 节的跨脚本测试守住。

## 5. 失败模式

| 情况 | 行为 |
|---|---|
| 仓库还是 private | 发布预检拒绝；安装脚本与 `crew update` 拿到 404：`cannot download <url> (HTTP 404)`，hint `the release is not public yet, or the version does not exist` |
| 没网、代理拦截、GitHub 慢 | curl 期限（清单 20 秒、产物 10 分钟）；CLI exit 3、页面就地显示错误；装到一半不影响旧程序（只在最后 rename） |
| sha256 不符 | 安装脚本删临时文件、exit 1、目标不动 |
| 安装脚本被换成坏的 / 下载被截断 | sh 先把脚本下载成文件再运行（不是管道），下载失败不会执行半截；crew 装完核对 `--version`，不对就 exit 3 |
| 只升了一边，`api` 不等 | 外壳失败屏：外壳旧 → 「Update crew app」按钮；serve 旧 → 给 `crew update` 命令 |
| WSL 侧更新成功、app 更新失败 | 正在跑的 serve 仍是旧进程，界面照常；`install.ps1` 弹框说明并重开旧 app；旧 app 拉起新 serve 时若 `api` 变了，走上一行 |
| `update_app` 下载失败 | 外壳不退出，页面显示错误 |
| app 运行中从 CLI 更新 Windows | `install.ps1` 改名替换；提示重启 app |
| 改名失败（文件被别的程序独占） | 把已改名的改回去，exit 1，hint 先退出 crew app 与员工 |
| setup.exe 失败 | 改回旧文件，exit 3，日志路径给出来 |
| 源码构建点更新 | 409 / exit 1，hint 用 make 的写法 |
| 两个更新同时点 | serve 409；CLI 与 serve 同时跑：安装脚本的 `mv -f` 两次都是完整文件，后到的赢；Windows 两次改名，第二次的「旧版本」名字不同，不冲突 |
| 发布脚本中途失败 | 第 3.4 节两张表 |
| 发布脚本在没有终端的环境里跑（agent 的工具调用、管道） | 闸门 exit 1，什么都不推 |
| 清单 `schema` 升了，旧 crew 读不懂 | exit 1，hint 用一行命令重装（新安装脚本认新格式） |
| macOS 产物（未在真机跑过）起不来 | 安装脚本装完跑 `--version` 失败 → exit 3、旧程序不动；README 写明 macOS 是尽力而为 |

## 6. 迁移与回滚

### 6.1 上线顺序

| 步 | 内容 | 可观测 | 回退 |
|---|---|---|---|
| 0 | 第 8 节已定（2026-12-14）；本 ADR、PLAN §4.41、DESIGN 第 39 条合入 | `make test-lib M=arch_tests` | — |
| 1 | #460 发布脚本 + `CHANGELOG.md` + `LICENSE`（MIT）+ 版本一致检查 + `make dist`；#461 安装脚本 + NSIS 小改（并行） | `make dist V=0.1.0` 产出完整目录；`make install-test`、`make release-test` 通过 | revert；`release-dist/` 在仓库外，删掉即可 |
| 2 | #462a 抽 `infra::fetch` / `infra::job`（纯搬家，hc 的测试全绿） | `make test-lib M=hc`、`make test-file T=serve_hc` | revert |
| 3 | #462b `update/` + `crew update` + serve 路由（`API_LEVEL` +1）；#462c 外壳 `update_app` | `tests/cli_update.rs`、`tests/serve_update.rs`、外壳单测 | revert 两个提交，`API_LEVEL` 退回 |
| 4 | #463 页面（先 demo） | `make check-web` | revert |
| 5 | 真机验收（verifier）：用两次 `make dist`（如 `V=0.1.0`、`V=0.1.1`）的产物当本地 release，`CREW_RELEASES_URL=file://…` 指过去，走一遍一行安装与 0.1.0 → 0.1.1 的自更新（Windows app、WSL 两侧、CLI） | 第 7 节真机项逐条通过 | 修了重来；什么都没公开 |
| 6 | 用户把仓库改为公开，本人执行 `make publish V=0.1.0`；#464 文档同时合入（README 的一行命令此前会 404） | `releases/latest/download/sha256.sum` 与本地相同；新 WSL 发行版与新 Windows 用户上一行命令装成 | `gh release edit --draft=true`；不删 tag |
| 7 | 下一个版本发布后，在真机上从 0.1.0 经 GitHub 自更新 | app 与 CLI 都升到新版 | 发补丁版 |

第一个公开版本 0.1.0 已经带 `crew update` 与 app 更新（Q6），用户不需要「第一次手动升」。

### 6.2 对看板 #460–#464 的调整

见报告「对 #460–#464 拆分的调整」；要点：#462 拆成 a（抽公共件）/ b（库、CLI、serve）/ c（外壳 `update_app`，新卡）；加一张 verifier 真机卡；#461 不必等 #460（只依赖本文定的清单格式）；#462b 用假安装脚本开发，只有端到端联调等 #461。

### 6.3 回滚

- 发布：已公开的版本不撤 tag；有问题就把 release 改回草稿，`latest` 回到上一版，再发补丁版。
- 自更新：用户侧装错了版本，`crew update --version <旧版本>` 或一行命令带 `--version` 降回去；Windows 上 `*.old` 文件在下次运行 `install.ps1` 前都在。
- 代码：每张卡独立 revert；`API_LEVEL` 跟着 revert。清单 `schema` 一旦发出不改语义，只加字段。

## 7. 验证方式

| 决定 | 验证 |
|---|---|
| 闸门：没有手打版本号不推送 | `make release-test`（`scripts/release-test.sh`，临时 git 仓库 + 本地 bare 远端 + 假 `gh` 记 argv）：`gate_refuses_without_a_tty`（`setsid` 无终端，exit 1，远端 refs 不变、假 gh 日志为空）、`gate_refuses_a_wrong_answer`（`script` 给伪终端，答错版本号）、`gate_accepts_the_typed_version_then_publishes_in_order`（argv 逐条断言 ①–⑥ 的顺序） |
| 发布可重来 | `resume_after_an_upload_failure_reuploads_with_clobber`、`resume_skips_what_the_remote_already_has`、`a_failed_check_undoes_the_local_commit_and_tag`、`abort_refuses_once_the_tag_is_pushed` |
| 版本号规则 | `version_must_be_three_numbers_and_newer`、`bump_changes_exactly_five_files`、`empty_unreleased_refuses_to_publish`；`arch_tests::release_versions_match` |
| 缺平台要大声说 | `missing_platform_is_listed_in_the_summary_manifest_and_notes` |
| musl 静态链接 | 发布阶段 6 的检查；附录 B 实测 |
| 清单格式三方一致 | `make install-test` 用发布脚本的组装函数生成假 release（假 `crew` 脚本），`install.sh` 从 `file://` 装；`update::tests` 解析同一份生成物（fixture 由 `scripts/release/lib.sh` 生成并入库在 `tests/fixtures/release/`，`release-test` 断言重新生成的与入库的相同） |
| 安装脚本 | `make install-test`：`installs_into_an_empty_dir`、`reinstall_replaces_atomically`、`installs_a_given_version`、`sha256_mismatch_leaves_the_target_untouched`、`unsupported_platform_lists_the_supported_ones`、`upgrades_the_crew_already_on_path`、`warns_when_another_crew_comes_first`；Windows：`make install-test-win`（WSL 里经 interop 跑 `install.ps1 -DryRun` 与 sha 不符的拒绝），完整安装在真机清单 |
| CLI 自更新 | `tests/cli_update.rs`（假 `curl`，同 `tests/common/curl.rs`）：`check_reports_newer_and_exits_0`、`check_json_has_the_documented_fields`、`update_runs_that_versions_installer_into_the_exe_dir`（完整 argv）、`source_build_is_refused_with_a_hint`、`network_failure_exits_3_with_hint`、`installer_that_leaves_the_old_version_exits_3`；单测 `plan_refuses_windows_outside_the_app_dir`、`manifest_refuses_an_unknown_schema`、`manifest_picks_the_asset_for_this_platform` |
| serve 接口 | `tests/serve_update.rs`：`latest_matches_cli_json`、`post_starts_a_job_and_sends_update_events`、`post_is_409_for_a_source_build`、`post_is_409_inside_the_app_dir`、`post_body_with_fields_is_400`；`arch_tests::desktop_expects_the_served_api_level` |
| 外壳只搬运 | `desktop/src/update.rs` 单测：`update_app_argv_is_exact`、`update_app_takes_only_three_numbers`、`app_updatable_only_for_an_installed_release_build`；`tests::capabilities_grant_the_windows_the_least_they_need` 加上 `update_app` |
| 页面顺序 | `update.test.ts`：`wsl mode updates crew in the distro before the app`、`a failed distro update leaves the app alone`、`native mode only updates the app`、`a source build shows the reason instead of a button` |
| Windows 改名替换、重开 | 真机清单（verifier）：app 开着、员工 `crew mcp` 开着时从 app 更新；从 CLI 更新；卸载后安装目录被删干净；断网；sha 不符 |
| 公开后能匿名装 | 第一次发布后，在新 WSL 发行版与 Windows 用户上各跑一行命令 |

## 8. 已定（2026-12-14）

出处：用户 2026-12-14 与 Commander 的问答，经 Commander（shell-5）hc 转达。Q1、Q2、Q6 是用户明确选的；Q3、Q4、Q5、Q7、Q8 是用户说「都按你的推荐」。

| # | 问题 | 决定 | 谁定 | 落在哪 |
|---|---|---|---|---|
| Q1 | 许可证 | **MIT**。`LICENSE` 文件留给 #460 加，README「许可证」一节随 #464 改掉「待定」；产物附 Rust 依赖的许可证原文 | 用户 | §3.2；PLAN §4.41.8 UP-R |
| Q2 | 自动检查新版本 | **app 启动时查一次，之后每 24 小时查一次，只显示入口、不自动安装；CLI 不自动查** | 用户 | §2.8、§3.7；PLAN §4.41.6 |
| Q3 | macOS | **本轮不出 macOS 产物，不放 SDK**；`make dist-macos` 照写，缺 SDK 时报 `MISSING`。没选的：用户提供 SDK（Xcode 许可只允许 Apple 硬件）、让 crew 在 macOS 上不链 framework（要改 Linux / Windows 也在用的依赖，未实测）、借 Mac | 用户（按推荐） | §2.4、§3.2 |
| Q4 | Linux app | **本轮只出 CLI** | 用户（按推荐） | §3.2 |
| Q5 | 签名 | **本轮不签**（Authenticode、minisign 都不做）；README 写明浏览器下载 setup.exe 会提示「未知发布者」 | 用户（按推荐） | §2.6 |
| Q6 | 第一个版本与时机 | **自更新做完后发 0.1.0**（第一个公开版本就能自更新）；发布前的真机验收用本地产物 | 用户 | §3.3、§6.1 |
| Q7 | Linux / macOS 缺省安装目录 | **`~/.local/bin`**，PATH 上已有 crew 时原地升级 | 用户（按推荐） | §3.5 |
| Q8 | `crew mcp` 程序被换就自动 exec 新版 | **不做**：旧版本跑到员工重启为止，需要时 CHANGELOG 写「重启员工」 | 用户（按推荐） | §3.8 |
| Q9 | 更新时带不带更新日志 | **app 里直接显示日志正文**（不只是 `notes_url` 链接）；跨版本更新**只显示最新一版**的日志。实现：清单加可选字段 `notes`（§3.2），`UpdateCheck` 加 `notes`（§3.6），schema 与 `API_LEVEL` 都不动（回复里只加字段，PLAN §4.31.3）。2026-12-14 用户在问答里选定（看板 crew-rs#476） | 用户 | §3.2、§3.3、§3.6；PLAN §4.41.1、§4.41.5、§4.41.6 |

没有未决项。

## 附录 A：DESIGN 修改稿（2026-12-14 经 Commander 授权，由架构师写入 `docs/DESIGN.md`；下面是当时的草稿，DESIGN 里的定稿按第 8 节补了决定）

新增第 39 条：

> 39. **发布在本机构建、人工确认后才上传；安装与自更新走同一套安装脚本。**（2026-12-14 用户提出；ADR 0012，PLAN §4.41）不用 CI：`scripts/release.sh` 在本机（WSL）构建 Linux（musl 静态）CLI、Windows app 安装包（带同版本 `crew.exe`），macOS 尽力而为、缺了就在清单与说明里写明；推送与上传之前必须在终端里手打版本号确认，没有终端或答错就什么都不推。每个 release 带 `crew-release.json`、`sha256.sum` 与当版的 `install.sh` / `install.ps1`。`crew update` 与 app 的更新都是下载目标版本的安装脚本、装到当前程序所在目录；源码构建不自动替换。app 的更新由外壳运行 `install.ps1`（第 15 条的「更新」），外壳不解析清单；WSL 模式先更新发行版里的 crew，再更新 app。

第 15 条「负责窗口、托盘、更新」后加：「（更新的做法见第 39 条）」。

第 16 条末尾加：「macOS 的发布产物尽力而为（第 39 条）。」

验证表加一行：`| 39 发布与自更新 | PLAN §4.41 的验收：make release-test（闸门）、make install-test、tests/cli_update.rs、tests/serve_update.rs、arch_tests::release_versions_match |`

## 附录 B：本机实测（2026-12-14，WSL2 Ubuntu，glibc 2.39，rustc 1.94.1）

全部在仓库外的 `/tmp/crew-macx/` 里做：源码是 `git archive HEAD`（main 956b8bb 之后的本分支）的拷贝，工具链是 `~/.rustup/toolchains/stable-…` 的拷贝加装两个 rust-std（`aarch64-apple-darwin`、`x86_64-unknown-linux-musl`，从 static.rust-lang.org 下载并按 channel 清单核对 sha256），target 目录独立，不碰用户的 rustup 与共用 target。命令与输出原文在报告 `~/.crew/reports/release-design.md` 的「证据」一节。

| # | 试了什么 | 结果 |
|---|---|---|
| B1 | `cargo build --release --locked --target x86_64-unknown-linux-musl -p crew-rs --bin crew`（不装 musl-gcc） | 17.5 秒编完。`file`：`static-pie linked`；`readelf -l` 没有 `INTERP`；`ldd`：`statically linked`；7.4 MB（未 strip），`gzip -9` 后 2.9 MB；`crew --version` → `crew 0.0.1`，`crew serve --help` 列出 `--stdio`，临时 `CREW_HOME` 下 `crew lint` → `lint ok` |
| B2 | 同样的命令换 `--target aarch64-apple-darwin`，默认链接器 | 所有 crate 都编过，**链接失败**：`cc: error: unrecognized command-line option '-framework'`；rustc 提示找不到 `xcrun` / `SDKROOT`。链接参数里要 `-framework CoreFoundation -framework CoreServices -liconv -lSystem` |
| B3 | zig 0.15.2（ziglang.org，sha256 核对）+ cargo-zigbuild 0.25.0，`cargo zigbuild --release --locked --target aarch64-apple-darwin` | **链接失败**：`unable to find framework 'CoreFoundation'`、`unable to find framework 'CoreServices'`。zig 自带的 darwin 目录只有 `libSystem.tbd` 与 `SDKSettings.json`，没有任何 framework |
| B4 | 谁要这两个 framework | `cargo tree -p crew-rs -e normal --target aarch64-apple-darwin`：`chrono`（`clock`）→ `iana-time-zone` → `core-foundation-sys`；`notify`（缺省的 FSEvents 后端）→ `objc2-core-foundation`、`objc2-core-services` |

结论：没有 macOS SDK，本机出不了 macOS CLI；用户据此定本轮不出（第 8 节 Q3）。没有试的：带 SDK 的链接、`x86_64-apple-darwin`、产物能否在真机运行、zig 输出是否带 ad-hoc 签名。

下载速度：ziglang.org 约 75 KB/s（53 MB 的 zig 下了二十多分钟），static.rust-lang.org 约 0.5 MB/s。发布机第一次准备工具要预留时间。
