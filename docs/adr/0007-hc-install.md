# ADR 0007：crew app 里安装 / 手动更新 herdr-core（hc）

- 状态：**已接受（2026-12-09）**。出处：Commander 2026-12-09 经 hc 转达用户的拍板——「用户 2026-12-09 拍板 5 项全按推荐：1 crew serve 执行（API_LEVEL +1）；2 加兜底目录；3 Windows 用 System32 powershell.exe 绝对路径 + -NoProfile -NonInteractive，对话框显示原文；4 10 分钟期限、关 app 不中断、无取消；5 跨代不加 --force。另外 5 个界面默认也确认（不再标可改）」。五项的内容见第 8 节；落地为 DESIGN 第 36 条与 PLAN §4.37。
- 编号：本 ADR 用 0007、PLAN §4.37、DESIGN 第 36 条（Commander 同日决定）；`docs/dsh-adapter` 的草稿还没定，由它让号。
- 需求（用户 2026-12-09 原话）：「添加一个对话框，目的是安装 herdr-core，这个对话框会在 app 启动时没有检测到 hc 的时候提示是否下载，或是在用户需要更新 hc 的时候进行下载。windows+wsl 的话，就安装到 wsl；windows 的话，就安装到 windows。直接调用：Linux/mac `curl -fsSL https://releases.herdr.dev/core/install.sh | sh`；Windows `powershell -c "irm https://releases.herdr.dev/core/install.ps1 | iex"`」。同日用户决定：**不自动更新、不自动检查新版本**，只有设置页手动点「检查更新」才查，查到了也要手动点「更新」才装；启动时只在「没检测到 hc」时弹对话框。
- 界面：demo 已做完、用户看过（worktree `.crew/worktrees/hc-install-demo`，分支 `feat/hc-install-demo`，报告 `~/.crew/reports/hc-install-demo.md`）。界面只认 `web/src/shell/hcInstall.ts` 的 `HcInstaller` 接口；本 ADR 给它一个真实现，界面只做第 3.6 节列出的小补充。
- 关联：DESIGN 第 1、3、15、16、21、34 条；PLAN §1（层号）、§4.12（外壳启动、W5）、§4.27（serve 并发与 hc 期限）、§4.31（IPC、`API_LEVEL`）、§4.35（`EVENT` 帧）、§5.2–§5.3（Sandbox、假 hc）；ADR 0002、0003、0005。
- 本文写的测试名都是**尚未实现**的短名，实现时改成完整写法（PLAN §4.37.6 也照此办：`arch_tests::plan_test_names_exist_in_code` 会检查带 `模块::` 或 `文件::` 前缀的名字，短名不查）。

## 1. 问题与约束

**现状**（2026-12-09 在 main 05dbb08 上核对）：

- crew 找 hc 只有一条路：`CREW_HC`，否则让操作系统在 PATH 上找 `hc`（`src/hc/mod.rs::program`、`src/hc/invoke.rs::resolve_program`）。找不到时每个用到 hc 的请求报 `cannot run hc (hc): …`，hint 是「install the hc from herdr-core, or point CREW_HC at an executable hc」。app 里看到的是左栏 / 协作图的 502，没有任何引导。
- **`crew serve` 不依赖 hc 启动**：只在具体请求里调 hc。实测：`CREW_HC=<不存在的路径> PATH=/usr/bin:/bin crew serve --stdio` 照常输出 `CREW-STDIO/1` 和 hello（`api: 6`），stdin 关闭后正常退出（by-worktree 的 8ec78dd 构建）。所以「没有 hc」不会让外壳进失败屏，安装对话框可以在 serve 就绪之后由 serve 驱动。
- 外壳在 WSL 模式下用登录 shell 的 PATH 启动 serve（#163，`desktop/src/launch.rs::WSL_PROBE_SCRIPT`、`crew_launch`），PATH 缓存在 `cache.json`、后台刷新；本机模式下 serve 继承外壳进程的环境。
- 安装脚本（2026-12-09 下载到 `/tmp` 只读，未执行；要点见附录 C）：
  - `install.sh` 装进 `${HC_INSTALL_DIR:-~/.local/bin}/herdr-core`，只有 PATH 上**没有** `hc` 时才在旁边建 `hc` 软链。版本来自 `https://releases.herdr.dev/core/latest.json`。已装过的走 `herdr-core update --from <新文件>`（「running terminals keep running」）。不改 PATH，只在 `~/.local/bin` 不在 PATH 上时打印一句 `Add … to your PATH to use hc.`。
  - `install.ps1` 装进 `%LOCALAPPDATA%\Programs\herdr-core\herdr-core.exe`（旁边是 ConPTY），PATH 上没有 `hc` 时建硬链 `hc.exe`。把该目录写进**注册表里的用户 PATH** 并广播环境变化，**但已经在跑的进程（crew app、它拉起的 crew.exe serve）的 PATH 不会变**。更新同样走 `update --from`。
  - `hc update` 的帮助：「Swap this hc for another build and restart (terminals keep running)」；`--force` 才允许降级或跨「protocol generation」。
  - `latest.json` 当天内容：`{"version":"0.1.23","generation":1,"notes":"…","targets":{"linux-x86_64":{"url","sha256"},…}}`。
- `hc --version` 输出 `hc 0.1.21`（本机实测）；`hc server status --json` 里也有 `version`，但它要连 core，不用它。

**受影响的人**：第一次装 crew app 的用户（还没装 hc）；hc 有新版本、想在 app 里升级的用户。

**不能动的约束**：

- DESIGN 第 15 条：外壳只搬运，不写业务判断，不调用 hc，不依赖主 crate。
- PLAN §1：只有 `src/hc/` 调用 `hc`、读 `CREW_HC`；起子进程的文件登记在 `arch_tests::SPAWN_ALLOWED`。
- 主 crate 不引入异步运行时；新增依赖要先写 PLAN §2。
- PLAN §4.27：serve 的写请求只有一个写线程，不能被长任务占住。
- DESIGN 第 21 条：Rust 的用户可见文字只写英文。
- 用户决定：不自动检查、不自动更新；只用这两条固定命令。
- 测试不联网、不碰真实 `~`（AGENTS.md「测试」）。

## 2. 方案对比

### 2.1 谁跑安装命令（主决定）

| 方案                                                    | 做法                                                                                                                     | 代价                                                                  | 风险                                                                                                                                                   | 回滚难度                                                 |
| ----------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------- |
| 0：什么都不改                                               | 对话框只显示命令，让用户自己复制到终端跑                                                                                                   | 0                                                                   | 不满足需求（用户要「直接调用」）；Windows 原生装完后 app 仍找不到 hc（PATH 是旧的，见下文 3.2），用户以为没装上                                                                                 | —                                                    |
| **A：serve 跑（选定）**                                     | 库 `src/hc/install.rs` 负责找 hc、看版本、取最新版本、跑脚本；serve 加 3 条路由，进度经 §4.35 的 `EVENT` 帧（新 topic `hc`）通知页面重取；外壳只改 `EXPECTED_API` | 库约 400 行 + serve 约 80 行 + 页面约 200 行，`API_LEVEL` 升一号                 | 依赖 serve 已就绪（已核对：没有 hc 时 serve 照常起来）；serve 中途重启时丢掉进度（见第 5 节）                                                                                         | 低：撤掉路由和页面实现，`API_LEVEL` 退回；已装上的 hc 留在用户机器上，crew 不需要删 |
| B：外壳跑                                                 | 外壳按运行位置执行 `wsl.exe -d <发行版> --exec /bin/sh -c …` 或 PowerShell，经新的 Tauri Channel 把输出流给页面                                | 外壳新代码 + 新 IPC 命令 + Channel；还得自己跑 `hc --version` 判断有没有装、装没装好         | **违反 DESIGN 第 15 条**（外壳要判断 hc 在不在、版本新旧，还要调 hc）；WSL 里的 PATH、`HC_SESSION`、keep-awake 的处境 serve 已经处理过，外壳要再处理一遍；`desktop/` 的测试要 webkit2gtk，Linux CI 上测不全 | 中：外壳和页面都要撤                                           |
| C：新 CLI `crew hc install` / `crew hc status`，serve 调库 | 同 A，再多一个 CLI 子命令                                                                                                       | A 的全部 + CLI 解析、`--json`、`--help` 英文测试、teamup skill 同步、PLAN 的 CLI 小节 | 和 A 相同；终端用户本来就能直接跑那条 curl 命令，CLI 没有新增能力                                                                                                              | 低，但 CLI 一旦发布就是接口，删要走废弃流程                             |

**选 A**。B 把业务判断放进外壳，正好是 DESIGN 第 15 条禁止的，而且 WSL 环境、PATH 的处理要在外壳里再写一份。C 比 A 多出来的只是一个 CLI 入口，用户在终端里直接跑那条 curl 命令就行，现在没人需要它。A 的库函数写成和传输无关，以后真要 CLI，在 `src/cli/` 加一层薄壳即可，是纯增量，可逆。

### 2.2 日志怎么回到页面

| 方案                                  | 做法                                                                                                  | 结论                                                                                                                |
| ----------------------------------- | --------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------- |
| 页面定时轮询 `GET /api/hc`                | 安装中每 300–500 ms 拉一次                                                                                 | 不选：DESIGN 第 34 条的原则是不轮询（用户 2026-12-07 否决过轮询）；而且已经有现成的推送通道                                                         |
| **`EVENT` 帧 topic `hc` + 页面重取（选定）** | serve 每有新输出就 `Hub::publish(r#"{"topic":"hc"}"#)`（最多 200 ms 一条，结束时必发一条），页面收到后 `GET /api/hc` 拿整份状态和日志 | 和 §4.35 的语义一致：事件只说「该去看看了」，丢一条、合并几条都不会出错；HTTP 调试口 `/api/events/ws` 自动带上，verify-crew 的替身不用改；外壳不用改（topic 只加不改，外壳不解析） |
| 复用终端流（`TERM_*` 帧），把安装当成一个终端         | —                                                                                                   | 不选：现在的终端流都是 hc 的终端，而这时偏偏没有 hc；为一段几十行的日志新开一种流，代价不划算                                                                |
| 日志放进 `EVENT` 的 payload              | —                                                                                                   | 不选：改变了 §4.35「事件不带内容」的约定，丢一条就少一行日志                                                                                 |

### 2.3 装好之后，hc 不在 PATH 上怎么办

| 方案                            | 结论                                                                                                                                                                                                                                                                                                                        |
| ----------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| 什么都不做                         | 不选：原生 Windows 上一定会出问题（脚本改的是注册表里的 PATH，已经在跑的 app 和 serve 拿不到）；WSL 里如果装之前 `~/.local/bin` 还不存在（Ubuntu 的 `.profile` 只在这个目录存在时才把它加进 PATH），serve 的 PATH 里也没有它。结果就是装完了 crew 还是找不到 hc                                                                                                                                             |
| 装完让外壳重启 serve、重新探测登录 PATH     | 不选：对 WSL 有用，对原生 Windows 没用（外壳自己的 PATH 也是旧的）；还要给外壳加一个「重新探测」的 IPC，而外壳并不知道为什么要重新探测                                                                                                                                                                                                                                           |
| **找 hc 时加一处兜底：安装脚本的默认目录（选定）** | 顺序：`CREW_HC` → PATH 上的 `hc` → 安装目录里的 `hc` → 安装目录里的 `herdr-core`。安装目录是 `$HC_INSTALL_DIR`，没设时 unix 用 `~/.local/bin`，Windows 用 `%LOCALAPPDATA%\Programs\herdr-core`（Windows 上带 `.exe`）。走兜底时，crew 起 hc 子进程会把这个目录**加到子进程 PATH 的最前面**（只改那条子进程的环境，不改 serve 进程自己的）；core 由 crew 的这次调用拉起时，core 里的终端和员工就能按名字调到 `hc`（条件和更新时的处理见 3.2）。改动只在 `src/hc/` |

### 2.4 最新版本从哪查

| 方案 | 结论 |
|---|---|
| `hc update`（不带参数会自己下载最新版） | 不选：它会真的装，不是「查」 |
| 主 crate 引入 HTTPS 客户端（ureq + rustls） | 不选：为了一个 GET 引入 TLS 栈，违反「不为一个函数引入一个 crate」 |
| 外壳（已有 tokio）去取 | 不选：比较版本是业务判断（DESIGN 第 15 条） |
| **serve 调系统 `curl` 取 `latest.json`（选定）** | 安装脚本本来就要求有 curl（`install.sh` 的 `need curl`；`install.ps1` 要求 `curl.exe`，Windows 10 1803 起自带），所以不增加前提条件。和脚本看的是同一个文件。没有新依赖 |

## 3. 选定方案

### 3.1 总览

```mermaid
flowchart LR
  P[页面 HcInstaller] -->|api IPC| S[外壳 只搬运]
  S -->|REQUEST 帧| V[crew serve 路由]
  V --> L[库 hc::install]
  L -->|hc --version| H[hc]
  L -->|curl latest.json| R[releases.herdr.dev]
  L -->|sh -c / powershell| I[安装脚本]
  L -.on_change.-> E[events::Hub]
  E -.EVENT hc.-> S
  S -.serve-event.-> P
```

- **装到哪里由 serve 在哪决定，不另外判断**：WSL 模式下 serve 跑在发行版里，跑的就是 sh 那条，装进发行版；本机 Windows 下 serve 是 `crew.exe`，跑 PowerShell 那条；Linux / macOS 本机跑 sh 那条。页面的 `hcTarget(location, windows)`（demo 已有）只用来显示「装到哪里」，和 serve 选的命令是同一个结论（WSL 的 serve 一定是 Linux）。
- 外壳：只把 `EXPECTED_API` 和主 crate 的 `API_LEVEL` 一起升一号。没有新的 IPC 命令、事件或 capability。

### 3.2 库：`src/hc/install.rs`（L2，只依赖 L0）

**找 hc**（取代 `program()` 现在的「`CREW_HC` 或光秃秃的 `hc`」，并把现有的 `find_program` 合进来，`program_path()` 也改走它）：

```
locate(crew_hc, path, home, local_app_data, hc_install_dir, os, is_file: impl Fn(&Path) -> bool) -> Located { program, via: Env | Path | InstallDir | None, install_dir }
```

- 平台和「文件在不在」都作为参数传进来：PATH 按 `os` 用 `;` 或 `:` 自己切，路径按 `os` 拼，不用宿主平台的 `std::env::split_paths`。这样 Linux 上的 `cargo test` 也能覆盖 Windows 的分支（评审 P2-1）。
- `CREW_HC` 有值时原样用它，**不走兜底**（用户指定了就听用户的；测试的 Sandbox 也靠它）。
- 都找不到时 `program` 仍是 `hc`，`via = None`，报错文案不变。
- **PATH 前置走现有的 `envs` 参数**（评审 P2-2）：`invoke.rs`、`connect.rs`、`stream.rs` 三处 `Command::new` 不改，它们本来就收 `envs`。`src/hc/mod.rs` 里约 20 个 `xxx_with(&program(), …, &[])` 改成从一个私有的 `located_env()` 取 program 和 envs；`via == InstallDir` 时 envs 带 `PATH=<安装目录><分隔符><原 PATH>`，只改那条子进程的环境，不改 serve 自己的。`envs` 的元素类型放宽到能带 `OsString`，因为路径可能不是 UTF-8。不另设 `hc::command` 抽象。
- **前置什么时候有效**（评审 P1-2）：hc 终端的环境来自 core 进程，core 继承的是第一个把它拉起来的客户端的环境（hc 0.1.21 实测）。所以「core 和员工终端都能按名字调到 `hc`」只有在 core 是由 crew 这次带前置的调用拉起来时才成立：刚装完、crew 第一次调 hc 时就是这样。更新时 core 由脚本里的 `update --from` 重启，所以安装任务的子进程环境也用同一份 `located_env()` 前置（不改命令文本），不管新 core 的环境来自谁，都带着这个目录。真机清单 ③⑥⑨ 要查更新后**新开**的员工终端。
- **`--dry-run`**（评审 P2-3）：Linux 上的输出形状不变（仍然打印 `CREW_HC` 的值或光秃秃的 `hc`，`src/cli/dispatch.rs`），只有 `via == InstallDir` 时打印兜底找到的绝对路径。dry-run 打出来的 argv 不带 PATH 前置，照抄这条命令拉起的 core 里没有这个目录。connect 形状照旧。现有的 dry-run 测试都设了 `CREW_HC`，不受影响。

**状态**：`status() -> HcStatus`，跑 `<program> --version`，期限 5 秒（`HC_CALL_DEADLINE`）。`installable = via != Env && state != other`（评审 P1-4）。

| `state` | 条件 | 页面行为 |
|---|---|---|
| `ok` | 第一行匹配 `^hc (\d+)\.(\d+)\.(\d+)\S*$` | 不弹窗 |
| `missing` | 所有候选都启动失败且是 `NotFound`，或者 `CREW_HC` 指向的文件不存在 | `installable` 为真才在启动时弹「安装」对话框；为假（`CREW_HC`）时只在设置页显示 hint |
| `other` | 能跑，但输出不是 herdr-core（例如某个窗口管理器自带的 `hc`） | 不弹窗、不给安装按钮（`installable` 为假）。serve 给的 hint：`another program named hc comes first on PATH (<路径>); install herdr-core in a terminal with <命令>, then set CREW_HC to <安装目录>/herdr-core`。这一步要用户自己在终端里跑：装好以后 PATH 上那个仍然优先，crew 替他装也解决不了 |
| `broken` | 非零退出、超时或没有权限 | 不弹窗；设置页显示 `{error, hint}`；`installable` 为真时按钮是「安装…」（重装），`CREW_HC` 时没有按钮、hint 说改 `CREW_HC` |

**取最新版本**：`latest() -> Latest { version, generation }`。

- unix 上执行 PATH 里的 `curl`，Windows 上执行 `%SystemRoot%\System32\curl.exe`，argv 固定为 `-fsSL --max-time 10 https://releases.herdr.dev/core/latest.json`。
- 再套一层 15 秒期限，stdout 最多读 64 KiB，用 serde_json 解析，只读 `version` 和 `generation`。
- 不带查询参数、不带 cookie、不设自定义 User-Agent（curl 默认是 `curl/<版本>`），所以不会把用户的任何信息发出去。

**比较版本**：`newer(current, latest) -> bool`，只按数字比较 major.minor.patch，忽略 `-` 后面的后缀（与 `install.sh` 里那段 awk 的规则相同）。任何一边解析不了就报错，不猜。

**跑安装**：`Job`，同一时间只允许一个（`Mutex`）。

- **命令只有一份字面量**（评审 P1-1）。两段原文用 `macro_rules!` 定义，显示用的常量和执行用的文本都由 `concat!` 从它们拼出来（`concat!` 只收字面量，所以不能直接用 `const`）：
  - `INSTALL_SH` = `curl -fsSL https://releases.herdr.dev/core/install.sh | sh`（显示、复制）；unix 执行时 `-c` 的参数是 `concat!("exec >\"$1\" 2>&1 </dev/null; ", <同一段>)`。
  - `INSTALL_PS1_SCRIPT` = `irm https://releases.herdr.dev/core/install.ps1 | iex`（执行时 `-Command` 的参数）；`INSTALL_PS1` = `concat!("powershell -c \"", <同一段>, "\"")`（显示、复制）。
  - 执行 argv：
    - unix：`[<setsid>, "/bin/sh", "-c", <上面的 -c 文本>, "sh", <日志文件路径>]`。日志路径作为位置参数 `$1` 传进去，不拼进命令文本。`<setsid>` 依次找 `/usr/bin/setsid`、`/bin/setsid`（util-linux，不加依赖），找不到（例如 macOS）就去掉这一项、改用 `process_group(0)`。
    - Windows：`[%SystemRoot%\System32\WindowsPowerShell\v1.0\powershell.exe, -NoProfile, -NonInteractive, -Command, <INSTALL_PS1_SCRIPT>]`。
  - 界面显示、复制的是用户给的原文（`INSTALL_SH` / `INSTALL_PS1`）。Windows 上执行时和原文的差别只有三处：用绝对路径、加 `-NoProfile`（不跑用户的 PowerShell profile）、加 `-NonInteractive`（脚本要等输入时直接失败，不会卡住）。已定第 3 项（第 8 节）。unix 上多出来的只是把输出重定向到日志文件，脚本本身那段命令和原文逐字相同。
  - 页面那边的检查 `page_shows_the_commands_serve_runs` 只认一种写法：`web/src/shell/hcInstall.ts` 里的 `export const INSTALL_(SH|PS1) = <单行字符串字面量>;`，单引号、双引号都可以，字面量里出现反斜杠就算失败。认出来的值必须和 Rust 的 `INSTALL_SH` / `INSTALL_PS1` 逐字相同（demo 现在的两行正好是这种写法）。
- 环境：继承 serve 的环境，去掉 `HERDR_RELEASES_URL`、`HC_VERSION`、`HC_BUNDLE_ONLY`，保证装的就是「检查更新」看到的那个版本、从同一个地方下载；保留 `HC_INSTALL_DIR`（装到哪里是用户的选择）和 `HC_SESSION`（脚本里的 `update --from` 重启的就是 crew 在用的那个 core）；再加上 `located_env()` 的 PATH 前置（见上）。stdin 接 null。
- **输出写文件，不接管道**（评审 P0-1；Commander 2026-12-09 批准，取代原来的「日志只在内存里、不落盘」）。
  - 原因：脚本的 stdout/stderr 如果接 serve 的管道，serve 一退出，脚本下一次写输出就会被 SIGPIPE 杀掉（`set -eu` 下写失败也会退出）。死的位置正好在 `mv` 之后、建 `hc` 链接之前；install.ps1 也是先 `Write-Host`，后建 `hc.exe`、改 PATH。这样会留下 D4 本来要避免的半装状态。评审在本机用 sh 复现过：接管道时 rc=141、最后一步没执行；改成写文件后最后一步执行了。
  - 做法：原始输出写到 serve 所在系统的临时目录里，一个只有自己能读写的文件。`infra::fsutil` 新增一个函数 `create_private_temp_in(dir, prefix, ext)`（安装任务传 `std::env::temp_dir()`）：在该目录下用 `create_new` 建 `crew-hc-install-<serve pid>-<随机>.log`，unix 上权限 0600，返回路径和句柄（`only_fsutil_writes_files` 只放行 fsutil 写文件）。unix 用上面的 `exec >"$1"`；Windows 把句柄 `try_clone` 两份，经 `Stdio::from(File)` 接到 stdout、stderr。
  - 读取：读线程每 100 ms 读一次文件里新写入的字节（这是 serve 内部读文件，不是页面轮询），按行切开、扫描后放进内存里的日志；进程结束后再读一次，把剩下的读完，然后经 fsutil 删掉文件。
  - 对外（`HcView`、serve 的 stderr）只给扫描过的行；stderr 只记开始、退出码和耗时。
  - serve 中途退出时文件留下来，新的 serve 不认它（页面照 3.4 转失败）。下一次任务开始时，删掉同一前缀、修改时间超过 1 小时的残留文件，删不掉（Windows 上可能还开着）就跳过。
- 进程：unix 上经 `setsid` 起新会话（pgid 等于 pid）。不能另外再设 `process_group(0)`，否则子进程成了进程组组长，setsid 会 fork，`wait` 就会提前返回。这样关掉 app 时，WSL 结束 wsl.exe 那个会话的进程，也带不走脚本（这一点要真机确认，⑤a）。Windows 外壳结束 crew.exe 时不用 job object（`desktop/src/child.rs` 的 `stop` 只 `kill`），PowerShell 本来就不会跟着结束（⑤b 确认）。超时：unix `/bin/sh -c 'kill -s TERM -- -"$1"' sh <pgid>`，2 秒后 `-s KILL`（shell 内建的 kill，不加依赖；用 POSIX 写法：2026-12-09 H2 实测，dash 不认 `kill -TERM -- -<pgid>`，报 `Illegal number`、什么都不杀）；Windows `%SystemRoot%\System32\taskkill.exe /T /F /PID <pid>`。
- 日志：按 `\n` 和 `\r` 切行，去掉 ANSI 转义，每行最多 4 KiB；整份最多 **200 行、64 KiB**（评审 P2-5；超出就丢掉最早的，并在开头记一行「… N lines dropped」）。**每一行都先过 `infra::secrets::scan`**，命中就把整行换成 `[line hidden: looks like <模式名>]`（文件头约定：不回显原文）。
- 期限：`INSTALL_DEADLINE` 10 分钟（脚本用的是 `curl -fsSL`，下载时没有任何输出，没法按「多久没输出」判断卡住，只能看总时长）。到期就结束整个进程组，进失败页，原因是 `the install script did not finish within 10 minutes`。
- **成功与否由纯函数 `verdict(purpose, exit, before, after) -> Result<Option<Problem>, Problem>` 判定**（评审 P2-6），以重新查到的状态为准，不只看退出码。原因：sh 那条命令是 `curl … | sh`，curl 失败时 sh 读到的是空脚本，照样以 0 退出。
  - 安装：退出码 0 并且重新 `status()` 是 `ok`，才算成功。
  - 更新：退出码 0 并且版本号变了，才算成功。
  - **Windows 硬链接分支**（评审 P1-3，要真机确认）：install.ps1 建的 `hc.exe` 是 `herdr-core.exe` 的硬链接。如果 `update --from` 是「写新文件再改名」，`hc.exe` 会还指着旧内容。所以更新时版本没变、并且找到的 hc 就是 `<安装目录>\hc.exe` 的话（PATH 上别处的 `hc.exe`，例如包管理器装的，不进这一支，按第 5 节算失败；实现评审 P1-1），再跑一次安装目录里的 `herdr-core(.exe) --version`：它是新版本，就算成功，同时带一个 `problem` 提示用户：`hc.exe in <目录> still runs the old build (it is a hard link to the replaced file)`，hint 是 `delete <目录>\hc.exe and run the install again; the script recreates the link`。这件事同时要给 herdr-core 提 issue，由 Commander 决定谁提。
  - 其余都是失败。退出码 0 却找不到 hc 时，原因是 `the install script finished but hc was not found`，hint 给出安装目录和设 `CREW_HC` 的做法。
- `Job` 有一个内部构造函数，可以传 argv 和期限，单测用它配短期限和假脚本（照 §4.27「单测调带 deadline 参数的内部函数」）。测试放在外置文件 `src/hc/install/tests.rs`（`inline_tests_stay_short`）。

### 3.3 serve：路由与事件

`API_LEVEL` 升一号（新增路由要升，§4.31.3；以合并时 main 上的号为准，今天是 6 → 7），外壳的 `EXPECTED_API` 在同一个提交里改。

| 路由 | 线程 | 回复 |
|---|---|---|
| `GET /api/hc` | 读池 | 200 `HcView`（见下） |
| `GET /api/hc/latest` | 读池（最长约 15 秒，读池有 4 个线程，§4.27） | 200 `{"current": "0.1.21" \| null, "latest": "0.1.23", "newer": true}`；网络失败或清单坏了回 502 `{error, hint}` |
| `POST /api/hc/install` | 写线程，只负责把 `Job` 启动起来、立即返回 | 202 `HcView`（`job.phase = "running"`）；body 必须是 `{}`，带任何字段都是 400；已经有任务在跑回 409，hint `an install is already running; wait for it to finish`；`installable = false` 时回 409，hint 按原因给：`CREW_HC` 时是 `unset CREW_HC, or point it at the hc you want crew to use`，`other` 时同 3.2 状态表里的 hint |

`HcView`：

```json
{
  "state": "ok | missing | other | broken",
  "version": "0.1.21",
  "path": "/home/u/.local/bin/hc",
  "via": "env | path | install_dir",
  "installable": true,
  "problem": null,
  "job": {
    "purpose": "install | update",
    "phase": "running | done | failed",
    "log": ["…"],
    "exit_code": 0,
    "version": "0.1.23",
    "problem": null
  }
}
```

- `version`、`path`、`via` 在没找到 hc 时是 `null`。实现评审（2026-12-09）后的细化以 PLAN §4.37.3 为准：`CREW_HC` 指向不存在的文件时 `via = "env"`、`path` 是它的路径；没装时 `/api/hc/latest` 的 `newer` 为 `true`；空请求体按 `{}` 处理；409 不带 `conflict`。
- `installable` = `via != env && state != other`（评审 P1-4）。`env` 时为假，因为脚本不会装到 `CREW_HC` 指的地方；`other` 时为假，因为装好以后 PATH 上那个别的 `hc` 仍然优先，crew 替用户装了也一定判失败。**页面只在 `installable` 为真时给「安装 / 更新」按钮。**
- `problem`：`{error, hint}`，在 `other`、`broken`，以及 `missing` 且 `via == env` 时有值。
- `job.problem`：失败时是失败原因；成功时也可以带一个警告（3.2 的 Windows 硬链接分支）。
- `job`：这个 serve 进程启动以来最近一次的任务；没有就是 `null`。`purpose` 由 serve 决定：当前 `state == ok` 就是 `update`，否则是 `install`。

事件：`events::HC_EVENT = r#"{"topic":"hc"}"#`，在 `Job` 开始时、有新的日志行时、结束时发。节流：两条之间至少隔 200 ms；节流窗口结束时，如果还有没发出去的变化，就补发一条（评审 P2-4：否则下载阶段 `curl -fsSL` 没有输出，前面那几行要等到结束才会显示）。`Job` 只拿到一个 `on_change: Box<dyn Fn() + Send>` 回调，库不知道 `Hub` 是什么（依赖方向是 serve → hc）。

### 3.4 页面：真实的 `HcInstaller`

- `web/src/api/hc.ts`：`getHc()`、`getHcLatest()`、`installHc()`（只经 `api` IPC）。`api/desktop.ts` 的 `parseServeEvent` 认出 `topic: "hc"`。
- `web/src/shell/hcInstaller.ts`：在 crew app 里（有 IPC）返回真实现。开发时的 mock 不替换安装器，而是在 mock 外壳的 `api` 后面假装 `/api/hc*` 并发 `topic: "hc"` 事件（`web/dev/mock/hc.ts`；H4 实现时改，Commander 2026-12-09 同意），web-mock 里跑的就是真实现。
  - `snapshot.installed`：`HcInstalled | null`（字段见 3.6；第一次 `GET /api/hc` 回来之前为 `null`，设置页显示「正在读取」），`target` 由 `get_desktop().location` 和平台推出来（`hcTarget`）。
  - 启动：`get_backend` 变成 `ready`（以及之后每次 `backend-restarted`）时 `GET /api/hc`。结果是 `missing`、`installable` 为真、并且本次运行还没点过「稍后」时，打开 `missing` 对话框。
  - `start()`：`POST /api/hc/install`；之后每收到 `topic: "hc"` 就 `GET /api/hc`，把 `job` 映射成 `installing` / `done` / `failed`。
  - `dismiss()`：在 `missing` 状态下点「稍后」，就在模块变量里记一笔「本次运行不再问」。这笔记录不写进 `app.toml`，下次启动会再问；换运行位置时窗口会重开，所以也会再问。
  - `check()`：`installable` 为假时不开对话框，设置页就地显示 `problem` 的 hint；没装时打开 `missing` 对话框；装了就 `GET /api/hc/latest`，`newer` 为真时打开 `update` 对话框，否则就地显示一行「已是最新」，失败时就地显示错误。
  - 设置页那一节的「安装… / 检查更新」按钮只在 `installable` 为真时出现。
  - 安装中 serve 重启了（`backend-restarted` 之后 `job` 变成 `null`）：转成 `failed`，`exitCode: null`，原因是 `crew serve restarted during the install, so its outcome is unknown; retry if needed`；失败页另起一行显示当前版本（`GET /api/hc` 是 `ok` 才有，没有就不提版本；H4 实现时改，Commander 2026-12-09 同意）。
  - 更新成功后调 `TermSessions.backendRestarted()` 的同一个入口（hc core 重启了，旧的终端流都会结束，不等退避直接重连），并重取 `instances` 和协作图。

### 3.5 界面默认（Commander 提的默认，用户 2026-12-09 确认，不再是可改项）

1. 安装中不能关：没有按钮，Esc 无效。兜底是 10 分钟的期限（已定第 4 项）。
2. 对话框打开时焦点在「稍后」。demo 现在落在复制按钮上，要改一行。
3. 点「稍后」后本次运行不再问，下次启动再问。
4. 「已是最新」在设置页那一节就地显示一行，不弹 toast。
5. 失败页保留命令显示。

### 3.6 界面要补的（demo 没有）

- `HcSnapshot` 加一个 `check: null | {kind: "checking"} | {kind: "latest", version} | {kind: "error", error, hint}`，设置页那一节显示一行。
- `HcInstalled` 加 `problem` 和 `via`：`other` / `broken` 时显示 `{error, hint}`；`via == "install_dir"` 时多显示一行说明——hc 装在 `<目录>`，这个目录不在你的 PATH 上，crew 能找到它，你自己开的终端要先把它加进 PATH。
- `failed` 加一个可选的 `problem: Text`，用于「退出码 0 却没找到 hc」「超时」「serve 重启」这几种情形，取代「exited with code 0」这种让人看不懂的说法。
- `done` 加一个可选的 `problem: Text`，用于 3.2 的 Windows 硬链接警告。
- `HcInstalled` 加 `installable`，设置页按它决定显不显示按钮。
- 以上都只是在现有接口上加字段，`hcDialogView` 和对话框的结构不变。

## 4. 模块边界与依赖方向

- `web/src/shell/*` → `web/src/api/hc.ts` → Tauri `api` IPC → 外壳（原样转发）→ `serve`（L4）→ `hc::install`（L2）→ `infra::secrets`、`infra::fsutil`（L0）。
- 跨边界只走 3 条 HTTP 形状的路由和 1 个事件 topic。外壳看不到任何 hc 的概念。
- `hc::install` 不依赖 `serve`，事件通过回调传出去。
- `arch_tests::SPAWN_ALLOWED` 加 `"hc/install.rs"`（起脚本、curl、`--version`、kill / taskkill）。
- 建、删日志临时文件只经 `infra::fsutil` 的新函数（`only_fsutil_writes_files`）。
- **每个抽象挡住哪种变化**：
  - `Located` / `located_env()` 挡的是「hc 装在哪、怎么找到它」的变化（脚本换目录、以后加别的兜底）：约 20 个调用点和三处 `Command::new` 不用跟着改，PATH 前置走现有的 `envs` 参数。
  - `verdict` 是纯函数，挡的是「什么算装好了」这条规则的变化（例如 Windows 硬链接分支），不用起进程就能测。
  - `Job` 的回调挡的是传输方式的变化：stdio、HTTP，或者以后的 CLI。
  - `HcInstaller` 挡的是 mock 与真实实现之间的差别，demo 已经有了。
  - 除此之外不新增抽象。
- 抽掉任一模块还能演进吗？
  - 去掉页面：路由照样能用 curl 测。
  - 去掉库的 `Job`：查找和状态仍然有用。
  - 会一起改的是 `hc::install` 的 `HcView` 和 `web/src/api/hc.ts`，这是一份接口契约，由集成测试和 `API_LEVEL` 守着。

## 5. 失败模式

| 情形 | 行为 |
|---|---|
| 没有网络 / 代理拦截 | 脚本里的 curl 失败，退出码非零（sh 那条可能是 0，但重新查状态是 `missing`）→ 失败页显示日志末尾，可以「重试」或复制命令手动装。`GET /api/hc/latest` 回 502，hint：`check the network or proxy, then try again` |
| 下载卡住、没有任何输出 | 10 分钟后结束整个进程组，进失败页 |
| 安装中又点了一次（双击、两个窗口） | 第二次 `POST` 回 409，页面继续显示正在跑的那个任务 |
| 安装中 serve 退出（关了 app，或者 W5 重启） | **不结束脚本**：两个脚本都是原子替换（`mv -f`、`update --from`），中途打断反而可能留下半截状态。脚本的输出写在临时文件里，不接 serve 的管道，所以 serve 退出不会让脚本因 SIGPIPE 死在「装好 `herdr-core`、还没建 `hc` 链接」的位置（评审 P0-1）；unix 上另起会话（`setsid`），WSL 结束 wsl.exe 的会话时也带不走它。新的 serve 不知道这个任务，页面转成失败（见 3.4），临时文件留到下一次任务开始时清理。用户「重试」时，旧脚本可能还在跑：两个脚本各用自己的 `mktemp` 目录，最后的替换是原子的，最坏结果是装了两遍。WSL、原生 Windows 分别实测（⑤a、⑤b） |
| 超时后结束进程组，恰好碰上 `update --from` 正在替换 | 依赖 hc 自己替换是原子的；实测项。发生的概率很低：下载完以后替换只要几秒 |
| 更新时 hc core 正在跑，员工终端都开着 | 交给脚本里的 `herdr-core update --from`：它会重启 core，终端照常（hc 文档原话）。serve 的终端流会结束，页面马上重连（3.4）。crew 不自己重启 core，也不碰用户的终端。新 core 的环境可能来自脚本，所以脚本的环境也带 PATH 前置（3.2）；更新后新开的员工终端能不能调到 `hc` 是实测项 |
| 原生 Windows 更新后 `hc.exe`（硬链接）还是旧的 | `verdict` 再看安装目录里的 `herdr-core.exe --version`：是新版本就算成功，同时带警告和 hint（删掉 `hc.exe` 重跑安装）。是否真会这样是实测项（⑨）；真会的话要给 herdr-core 提 issue |
| 跨 protocol generation 的新版本 | `update --from` 不带 `--force` 时会拒绝，脚本失败，失败页显示脚本输出的原因。crew 不加 `--force`（降级或跨代是用户自己的决定）。已定第 5 项 |
| PATH 上的 `hc` 是别的程序 | 状态是 `other`，`installable` 为假：不弹窗、没有安装按钮，`POST` 回 409。hint 让用户在终端里自己跑安装命令，再设 `CREW_HC=<安装目录>/herdr-core`（crew 替他装了，PATH 上那个仍然优先，也解决不了） |
| hc 是包管理器装的（PATH 上有、但不在安装目录里） | 更新会在安装目录里另装一份，PATH 上的那个仍然优先，版本没变，算失败；hint：`this hc (<路径>) was not installed by the script; update it the way you installed it` |
| `CREW_HC` 有值 | `installable = false`：不弹窗、没有安装 / 更新按钮，`POST` 回 409 并给出 hint；`CREW_HC` 指向不存在或跑不起来的文件时，设置页显示 `problem` |
| 原生 Windows 刚装完 | serve 的 PATH 是旧的，靠兜底在 `%LOCALAPPDATA%\Programs\herdr-core` 里找到；hc 子进程的 PATH 前面加上这个目录。新开的 PowerShell 终端能不能直接调 `hc` 列为实测项 |
| WSL 刚装完，`~/.local/bin` 原来不存在 | 靠兜底找到；下次 app 启动时登录 shell 的 PATH 会自然包含它（Ubuntu 的 `.profile` 规则） |
| PowerShell 的输出不是 UTF-8（Windows PowerShell 5.1 重定向时用 OEM 代码页） | 用 `from_utf8_lossy` 解码，路径里的中文可能显示成乱码。只影响日志的显示，不影响成功与否的判断（看的是退出码加重新查状态）。实测项 |
| 日志里出现像凭据的东西（例如代理 URL 里带了用户名和密码） | 那一行被替换掉。原文只在 serve 所在系统的临时文件里（unix 0600，Windows 在用户自己的 `%TEMP%`），任务结束就删；serve 中途退出时残留，下一次任务开始时删掉超过 1 小时的 |
| `GET /api/hc` 时 `hc --version` 卡住 | 5 秒期限后状态是 `broken`，不弹窗 |

## 6. 迁移与回滚

- 没有数据格式变化。crew 只写一个临时日志文件（任务结束就删，3.2）；hc 由脚本装到用户目录。不需要迁移。
- 分步上线（PLAN §4.37.8 的 H0–H5）。每一步可以观察的东西：
  - H2（库）：单测。
  - H3（serve）：`curl` 调 HTTP 模式的 serve 能看到 `HcView`。
  - H4（页面）：app 里真的出现对话框。
  - H5：真机清单（PLAN §4.37.7）。
- 回滚：revert 各提交，`API_LEVEL` 退回原来的号，外壳同步。已经装上的 hc 不用管。查找兜底如果单独回滚，就退回今天的行为：在 PATH 上找不到就报错。
- 兼容矩阵：

| 组合 | 结果 |
|---|---|
| 新外壳 + 新 serve | 功能完整 |
| 旧外壳 + 新 serve，或新外壳 + 旧 serve | hello 里的 `api` 对不上，显示失败屏和升级命令（§4.31.3 现有机制） |
| 新页面 + 旧外壳 | 不会出现：页面打包在 app 里，和外壳同一个版本 |
| HTTP 调试客户端 | 新增 3 条路由；`/api/events/ws` 多一种 topic，旧客户端按 §4.35 的约定忽略 |
| CLI（`crew dispatch` 等） | 行为变化：以前 PATH 上找不到 hc 就报 `cannot run hc`，现在安装目录里有 hc 就能跑通；`--dry-run` 只在 `via == InstallDir` 时打印兜底找到的绝对路径，其余输出形状不变（3.2）。设了 `CREW_HC` 的环境（包括全部测试）不受影响 |

- 调用方清单：
  - `src/hc/mod.rs`（约 20 个调用点改从 `located_env()` 取 program 和 envs；`invoke` / `connect` / `stream` 的 `envs` 参数放宽到能带 `OsString`）
  - `src/hc/invoke.rs` 的 `find_program` 合进 `locate`，`program_path()` 改走它；`src/cli/dispatch.rs` 的 dry-run 输出（3.2）
  - `src/infra/fsutil.rs`（建私有临时文件、删除）
  - `src/serve/mod.rs`（路由）
  - `src/serve/events.rs`（`HC_EVENT`）
  - `desktop/src/backend.rs`（`EXPECTED_API`）
  - `web/src/api/desktop.ts`、`web/src/api/hc.ts`
  - `web/src/shell/hcInstaller.ts`、`HcSection.tsx`
  - `.claude/skills/verify-crew/scripts/tauri-shim.js`（topic 原样转发，不用改，验证时核对一下）
  - 文档（评审 P2-8，放进 H4 的提交）：`docs/faq.md` 第 55 行附近和 `README.zh-CN.md` / `README.md` 第 30 行附近各加一句「crew app 找不到 hc 时会提示安装」；改 `README.zh-CN.md` 要同步英文译本并更新首行哈希（`make i18n-release-check`）。`docs/coding_agents/`、`skills/teamup/` 不涉及，CLI 报错的 hint 不改

## 7. 验证方式

| 关键决定 | 验证 |
|---|---|
| serve 不依赖 hc 就能启动 | `serve_starts_without_hc`（`tests/serve_stdio.rs`：去掉 `CREW_HC`，PATH 里没有 hc，能拿到 hello） |
| 查找顺序与兜底 | 单测 `locate_prefers_crew_hc_then_path_then_install_dir`、`locate_uses_localappdata_on_windows`（os 和 `is_file` 作参数，Windows 风格的 PATH 用 `;` 切）、`fallback_dir_goes_first_on_the_child_path`、`install_job_env_carries_the_fallback_dir`、`dry_run_prints_the_fallback_path_only_for_install_dir` |
| 只认 herdr-core | 单测 `version_line_parses_only_herdr_core`（`hc 0.1.21` 是 ok；`herbstclient 0.9.5`、空输出是 other） |
| 版本比较规则 | 单测 `newer_compares_major_minor_patch`（0.1.21 < 0.1.23，0.2.0 > 0.1.99，0.1.23-rc1 等于 0.1.23，解析不了就报错） |
| 命令固定、只有一份字面量 | 单测 `install_argv_is_exact`（unix 带 / 不带 setsid、windows，三份完整 argv；执行文本由同一段字面量拼出）；arch 测试 `page_shows_the_commands_serve_runs`（`web/src/shell/hcInstall.ts` 的两个常量与 Rust 的 `INSTALL_SH` / `INSTALL_PS1` 逐字相同；写法不合 3.2 的规则也算失败）；请求带字段时 400：`install_body_with_fields_is_400` |
| serve 退出时脚本照样跑完 | 集成测试 `tests/serve_hc.rs::install_finishes_after_serve_is_killed`（安装开始后 SIGKILL serve，`hc` 照样装好、日志文件留下）；单测 `job_survives_the_reader_going_away` 只验 `exec >"$1"` 重定向；真机 ⑤a、⑤b |
| 临时日志文件 | 单测 `private_temp_file_is_owner_only_and_unique`（fsutil，unix 0600、`create_new`）、`log_file_is_removed_after_the_job` |
| 不联网也能测完整流程 | 集成测试 `tests/serve_hc.rs`（unix）：测试在临时目录里写一个假的 `curl` 脚本放到 PATH 最前面（PATH 只给这个目录加 `/usr/bin:/bin`），记下自己的 argv。参数是 `install.sh` 时输出一段脚本，这段脚本把 `fake-hc` 复制到 `$HOME/.local/bin/hc`；参数是 `latest.json` 时输出清单。用例：`status_reports_missing_when_hc_is_nowhere`、`install_runs_the_fixed_command_and_finds_hc_afterwards`（断言假 curl 的完整 argv 和最后的 `HcView`）、`install_that_exits_0_without_hc_is_a_failure`、`second_install_while_running_is_409_with_hint`、`install_refuses_when_crew_hc_is_set`、`latest_compares_with_the_installed_version`、`latest_network_failure_is_502_with_hint` |
| 进度走事件 | `install_progress_arrives_as_hc_events`（`tests/serve_stdio.rs`：收到 `{"topic":"hc"}` 的 `EVENT` 帧） |
| 超时会结束整个进程组 | 单测 `job_times_out_and_kills_the_group`（短期限，假脚本里 `sleep 600 \| cat`，结束后两个 pid 都不在了） |
| 日志不回显凭据 | 单测 `log_lines_with_credentials_are_hidden` |
| 成功以重新查到的状态为准 | `verdict` 的纯函数单测：`update_without_a_version_change_is_a_failure`、`stale_hc_exe_link_is_success_with_a_warning`；集成测试同上 |
| 什么时候能装 | 单测 `installable_is_false_for_env_and_other`；集成测试 `install_refuses_when_crew_hc_is_set`、`install_refuses_when_another_hc_comes_first` |
| 事件节流补尾帧 | 单测 `throttle_sends_a_trailing_event` |
| 升了 `API_LEVEL` | `arch_tests::desktop_expects_the_served_api_level` |
| 页面的映射与「稍后」 | `web/src/shell/hcInstall.test.ts` 新增纯函数测试：`HcView` 映射成对话框状态、启动时什么情况下弹窗、「稍后」在本次运行内有效、serve 重启后转成失败 |
| 真机 | PLAN §4.37.7 的实测清单 |

假 hc 要补一项：`--version` / `-V` 输出 `hc ${FAKE_HC_VERSION:-0.1.21}`（PLAN §5.3）。Sandbox 要补两个方法：`without_hc()`（不设 `CREW_HC`）和 `path(…)`（覆盖 PATH）。

## 8. 已定（2026-12-09）与未决问题

用户 2026-12-09 拍板，五项都按推荐（出处见文首「状态」）：

| # | 决定 | 放弃了什么 |
|---|---|---|
| 1 | 由 `crew serve` 执行（方案 A），`API_LEVEL` 升一号；不做 CLI 子命令 | 外壳执行（违反 DESIGN 第 15 条）；CLI 入口（以后可在 `src/cli/` 加薄壳） |
| 2 | 找 hc 加兜底：`CREW_HC` → PATH → 安装脚本的默认目录，走兜底时 hc 子进程 PATH 前面加上该目录 | 保持「PATH 上找不到就报错」的旧 CLI 行为 |
| 3 | Windows 执行用 System32 下 `powershell.exe` 的绝对路径，加 `-NoProfile -NonInteractive`；对话框显示、复制原文 | 逐字照原文执行（受 profile 影响、PATH 上同名程序可能被调到） |
| 4 | 安装最多 10 分钟，到期结束整个进程组；关 app / serve 重启不中断脚本；没有「取消」 | 可取消（中途打断可能留下半截状态） |
| 5 | 跨 protocol generation 不加 `--force`，脚本拒绝就显示失败 | 检测到跨代时确认后加 `--force`（要改用户给定的命令） |

界面默认（第 3.5 节五条）同日确认。

设计评审（senior-be，`~/.crew/reports/hc-install-design-review.md`，1 P0 / 4 P1 / 8 P2）之后，Commander 2026-12-09 决定：

- P0-1：脚本输出写到 serve 所在系统的临时文件（0600，pid + 随机名，fsutil 新增建私有临时文件的函数，任务结束删除），对外只给扫描过的行；取代原来的「日志只在内存里、不落盘」（这一条原本是设计提议，不是用户决定，由 Commander 批准修改）。unix 用 `setsid`，找不到退回 `process_group(0)`；真机清单 ⑤ 拆成 WSL、原生 Windows 两条。
- P1-1～P1-4 全按评审推荐（P1-4 取前一种：`installable = via != env && state != other`，页面只在它为真时给按钮）。
- P2 1–8 全收。

逐条怎么改的见报告 `~/.crew/reports/hc-install-design.md` 的「第三轮」。

**未决问题：无。** 剩下的是需要实测确认的行为（PLAN §4.37.7 真机清单）：原生 Windows 刚装完时能靠兜底找到 hc、新开的 PowerShell 终端能调 `hc`；更新后**新开**的员工终端能调 `hc`（新 core 的环境来自谁）；员工终端开着时 `hc update --from` 不影响终端；Windows 上 `hc.exe` 硬链接更新后是不是还指着旧文件；关 app 后脚本能跑完、`hc` 链接 / `hc.exe` / 注册表 PATH 都在（WSL、原生 Windows 分开验）；超时结束进程组恰好碰上替换不会留下半截状态；PowerShell 的输出编码；PowerShell 子进程不闪窗口；macOS 没有机器。

## 附录 A、B：已落入正文

原来的 PLAN §4.37 修改稿、DESIGN 第 36 条修改稿已经合入 `docs/PLAN.md` §4.37（含 §1 模块表、§4.31.2 帧表、§4.31.3、§5.2、§5.3 的对应句子）和 `docs/DESIGN.md` 第 36 条（及其验证方式表的一行），以正文为准。第 15 条不改。

## 附录 C：安装脚本要点（2026-12-09 快照，只读，未执行）

| | `install.sh` | `install.ps1` |
|---|---|---|
| 装到哪里 | `${HC_INSTALL_DIR:-$HOME/.local/bin}/herdr-core`；PATH 上没有 `hc` 时才建 `hc` → `herdr-core` 软链 | `${HC_INSTALL_DIR:-%LOCALAPPDATA%\Programs\herdr-core}\herdr-core.exe` + `conpty\`；没有 `hc` 时建硬链 `hc.exe` |
| PATH | 不改；`~/.local/bin` 不在 PATH 上时打印 `Add … to your PATH to use hc.` | 改注册表里的用户 PATH 并广播，同时改**它自己那个进程**的 `$env:Path`；已经在跑的其它进程都拿不到 |
| 版本来源 | `$HERDR_RELEASES_URL/core/latest.json`（或者 `HC_VERSION` 指定的版本）的 `version`、`targets.<os-arch>.{url,sha256}` | 同左 |
| 校验 | sha256 与清单比对（同一个来源，只防传输损坏）；macOS 上用 `codesign` 验签名 | sha256 |
| 已经装过 | `herdr-core update --from <新文件>`：重启 core，终端照常；不带 `--force` | 同左 |
| 下载计数 | 下载 URL 后面加 `?src=install` 或 `?src=update`（脚本自己的行为） | 同左 |
| 失败 | `fail` → exit 1；但 `curl … \| sh` 在 curl 失败时 sh 退出码是 0 | `throw` → `powershell -c` 的退出码非零 |
| 需要 | curl、tar、sha256sum 或 shasum | curl.exe、`System32\tar.exe`（Windows 10 1803 及以上）；只支持 x64 |
