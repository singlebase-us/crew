> PLAN §3.6 在 2026-11-27 瘦身前的原文（基于 `bbd4ddd`），原样保留作历史记录：不再维护，里面的路径、测试名、行号可能已经过时。现行契约见 `docs/PLAN.md` §3.6。

### 3.6 系统提示文件（原生 Windows，DESIGN 第 17 条，W1b 实现）

现状（W1b 已实现）：只有原生 Windows 上的 pi、claude 把系统提示写成文件、argv 传路径；其他平台和 codex 仍以原文放在 argv 里（§3.4）。

**只在原生 Windows 改**（用户 2026-11-23 决定）：

| 方案 | 结论 |
|---|---|
| 只在原生 Windows 上让 pi、claude 写文件（**选定**） | Linux / macOS（含 WSL2）的代码路径、argv 期望值、`--dry-run` 输出都不变，现有测试不动；Windows 上系统提示不再占命令行（W0：整条只有 32767 个 UTF-16 码元） |
| 所有平台都写文件（W0 和本文初稿的建议） | 只有一条代码路径，还能去掉 Linux 上 `/proc/<pid>/cmdline` 暴露原文的问题；代价是 Linux 的 argv 期望值、dry-run 输出全部要改。不选，cmdline 暴露写进 §4.11 风险 |
| 都走 argv，Windows 上按命令行长度拒绝（原 §4.11 默认方案） | 系统提示上限 24000 字加内联任务 16000 字就超过命令行上限，等于要求 Windows 员工砍档案和记忆 |

- 判断写成纯函数 `agent::prompt_via_file(kind, os) -> bool`，只有 pi、claude 且 `os` 是 Windows 时为真；`run::plan()` 传 `std::env::consts::OS`。`promptfile` 模块只用 std，在所有平台上都编译，但只有这个函数为真时才被调用；所以文件名、清理规则这些逻辑在 Linux 的 `cargo test` 里就能测到。
- codex 没有读提示文件的参数，在所有平台都用 `-c developer_instructions=<文本>`；原生 Windows 上按命令行预算放行或拒绝（§4.11 第 5 项）。Q3 的各段上限和 `TOTAL_MAX_BYTES` 不变。

**位置与权限**：

- `<std::env::temp_dir()>\crew\`（默认即 `%USERPROFILE%\AppData\Local\Temp\crew\`），不存在就创建。靠 `%TEMP%` 继承来的 ACL（只有当前用户、SYSTEM、Administrators）保证只有当前用户能读写。不自己设 ACL：std 没有接口，`SetSecurityInfo` 的 FFI 要构造 SID 和 ACL 结构，手写容易错（§2「平台系统调用」）。
- `temp_dir()` 不在 `std::env::home_dir()` 之下时，在 stderr 警告后**照常启动**（用户决定）：`crew: the temp directory <path> is not under the user profile, so other users may be able to read the system prompt file` + `hint: point TEMP and TMP back at %USERPROFILE%\AppData\Local\Temp`。判断写成纯函数 `promptfile::outside_profile_warning(temp, home) -> Option<String>`。
- 不用 `~/.crew`（DESIGN 第 10 条：不是数据）、不用项目目录（第 4 条）。
- 写入用新增的 `fsutil::write_private_new(path, bytes)`：`OpenOptions::create_new(true)` → 写 → `sync_all`。不覆盖、不跟随已有文件；不走「临时文件 + rename」：文件名唯一、只写一次，fsync 之后路径才交给 hc 或 agent，不会被读到半截。

**文件名**：`<kind>-<instance>-<pid>-<unix_ms>.md`。`kind` 是 `hc`（派活）、`fg`（前台交互）或 `dry`（`--dry-run`）；`pid` 是 crew 自己的进程号；`unix_ms` 是写入时刻。实例名只含 `[a-z0-9_-]`（§3.4），可能带 `-`，所以从两端解析：第一段是 kind，最后两段是 pid 和 unix_ms，中间是实例名。解析不了的文件清理时不碰。

**写入顺序**（`run::plan()`，只在 `prompt_via_file` 为真时）：

1. 现有校验全部通过（员工可用、skill、MCP、上限、agent 二进制、`profile.args`）。
2. 对完整系统提示做凭据扫描（`secrets::scan`）。命中就 exit 1，只报段名（规程 / 档案 / 记忆）和模式名，不回显原文，提示「用 crew lint 定位并改掉后重试」；不写文件、不调 hc。受管文件写入时已经扫过，这里防的是手改的文件和用户覆盖的规程模板。Linux / macOS 不落盘，不加这一步，行为不变。
3. 清理过期文件（下文）。
4. 写文件，再拼 argv。
5. 派活模式下 hc 启动失败（exit 3）或之后任何一步出错，crew 先删掉本次写的文件再返回。

**清理：文件寿命等于实例寿命，由下一次 `crew run` 删**。不选「读完就删」：pi 在 `/reload` 时会重新解析 `--append-system-prompt` 的值，文件不存在时把路径字符串本身当提示文本，不报错（pi 1.6.0 源码里的 `resolvePromptInput`：路径存在就读文件，否则原样返回）；claude 的读取时机未实测；crew 也拿不到「agent 已经读过」的信号。不选「只按存活时间删」：短了会弄坏长期运行实例的 reload，长了让记忆在临时目录里多留。没有常驻服务（DESIGN 第 1 条），所以由下一次原生 Windows 上的 `crew run` 顺带清理自己的目录：

| kind | 删除条件 | 由谁、何时删 |
|---|---|---|
| `hc` | 实例名不在 `hc ls --json` 的本机终端名里（与实例名去重用的同一份列表，`address` 含 `/` 的远端终端已排除，§4.11 第 4 项），并且 mtime 超过 10 分钟 | 下一次非 dry-run 的派活 `crew run`（它本来就调 `hc ls`）。10 分钟宽限防止并发的另一次 `crew run` 在 hc 登记名字之前删掉刚写的文件 |
| `fg` | 文件名里的 pid 已经不存在 | crew spawn + wait，agent 退出后 crew 立即删；crew 被强杀留下的，下一次任何 `crew run` 用 `sys::process_alive(pid)`（`OpenProcess` + `GetExitCodeProcess`）判断 |
| `dry` | mtime 超过 1 小时 | 下一次任何 `crew run`。这段时间里 dry-run 打印的 argv 可以直接复制运行（用户同意） |

- dry-run 和前台模式不调 hc，只清理 `fg`、`dry`；`hc` 类只在派活模式、拿到 `hc ls` 结果之后清理。
- pid 被复用只会让文件多留一段，不会误删还在用的文件。
- 只扫自己的目录，不递归，只碰能解析的文件名。删除失败只在 stderr 警告，不影响上岗。
- 判断写成纯函数 `promptfile::stale(entries, live_names, is_alive, now) -> Vec<PathBuf>`，时钟和进程存活都从参数传入，单元测试不依赖真实时间和进程。
- 不再运行 `crew run` 时，文件留在用户临时目录里，直到系统清理。

**输出**：成功输出（`{staff, instance, …, prompt_bytes}`）不变；路径只出现在 argv 和 `--dry-run` 的输出里。

**验证**（W1b 合并时全部存在并通过）：

- 单元测试（纯函数或只用 std，Linux 上也跑）：`agent::tests::prompt_file_only_for_pi_claude_on_windows`、`promptfile::tests::name_roundtrip_with_dashes`、`promptfile::tests::unparsable_names_untouched`、`promptfile::tests::stale_hc_needs_dead_and_grace`、`promptfile::tests::stale_fg_by_pid`、`promptfile::tests::stale_dry_after_hour`、`promptfile::tests::temp_outside_profile_warns`、`fsutil::tests::write_private_new_refuses_existing`；`agent::pi::tests::windows_argv_uses_prompt_path`、`agent::claude::tests::windows_argv_uses_prompt_file_flag`（平台从参数传入）。`#[cfg(windows)]`：`sys::tests::current_pid_is_alive`。
- Linux 不变：`agent::pi::tests::argv_exact`、`agent::claude::tests::argv_exact`、`cli_run::*` 的期望值一字不改；新增 `cli_run::linux_run_writes_no_prompt_file`（`#[cfg(unix)]`，`TMPDIR` 指向沙箱，派活、前台、dry-run 后沙箱的临时目录里没有 `crew` 目录）。
- Windows 集成测试（`#[cfg(windows)]`，经 `scripts/win-test.sh` 运行）：`cli_run::windows_pi_prompt_file_matches_system_prompt`（断言完整 argv 含路径，文件内容与期望的系统提示逐字节相同）、`cli_run::windows_claude_prompt_file_flag`、`cli_run::windows_secret_in_prompt_refused_no_file_no_hc_call`、`cli_run::windows_hc_failure_removes_prompt_file`（W1c 起用 `FAKE_HC_RUN_ERROR`：`ls` 成功、`terminal.run` 回错误）、`cli_run::windows_dry_run_writes_prompt_file`、`cli_run::windows_stale_prompt_file_of_dead_instance_removed`（预置一个 mtime 在 11 分钟前、实例名不在假 hc `ls` 回复里的文件）、`cli_run::windows_temp_outside_profile_warns_and_starts`；`cli_lint::reports_forbidden_args` 补上两个新参数（所有平台）。
- 隔离：`Sandbox` 在 Windows 上把 `TEMP`、`TMP` 指向沙箱内的目录（§5.2），测试检查提示文件时不碰真实 `%TEMP%`。
- 联调：`scripts/win-e2e.sh`（真实 hc.exe + Rust 假 agent，用自己的 `HC_SESSION`，只清理自己启动的终端，不调用模型，不 `hc server stop`）。W1c 起派活经 `hc connect`：⓪两种 `--dry-run` 形状正确且不启动终端；①真实派活，`hc read` 核对假 agent 打出的提示文件字节数和 FNV-1a 摘要（确认 hc core 和 crew 看到的是同一个 `%TEMP%`），假 agent 的环境里有请求 `env` 的 `CREW_HOME`、`CREW_STAFF`、`PI_PROGRAM_STATUS`，也仍有 core 的 `SystemRoot`、`USERPROFILE`，`PATH` 只有一份，`hc get` 核对 labels、cwd；②该实例 `hc kill` + `hc rm` 后，预置它的 `hc` 类文件和一个在线实例的文件（mtime 都在 11 分钟前），再派一次活：旧文件被删、在线实例的保留，派活成功；③从 hc 终端里派活（不带 `--report-to`），新终端的父终端和系统提示里的回报地址都是调用方；④agent 不是有效映像，hc 报 `spawn_failed`，crew exit 3，本次写的文件被删。hc 0.1.22 在第④种失败之后，同一个 core 的启动、kill 都报 `the holder did not answer`，所以第④步放在最后，并用单独的 `<HC_SESSION>-broken` core。
