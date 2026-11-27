> PLAN §5 在 2026-11-27 瘦身前的原文（基于 `bbd4ddd`），原样保留作历史记录：不再维护，里面的路径、测试名、行号可能已经过时。现行契约见 `docs/PLAN.md` §5。

## 5. 测试策略

### 5.1 组织

| 层 | 位置 | 测什么 | 约束 |
|---|---|---|---|
| 单元测试 | 各模块内的 `#[cfg(test)] mod tests` | 纯函数：路径匹配、project-key、凭据、标题平移、argv 拼接、TOML 转义、额度 | 不启动进程；需要文件的用 `tempfile::TempDir` |
| 集成测试 | `tests/cli_<命令>.rs` | 编译出来的 `crew` 二进制：参数、退出码、stdout/stderr、`--json` 的结构、文件副作用 | 只能通过 `tests/common` 的 `Sandbox` 启动 |
| 并发测试 | `tests/cli_mem_concurrency.rs` | 多进程写同一员工 | 同上 |
| 联调 | `scripts/e2e-run.sh` | 真实 hc + 假 agent | 独立的 HC_SESSION，不进 `cargo test` |
| Windows 测试 | `scripts/win-test.sh`、`scripts/win-e2e.sh`（§4.11） | 交叉编译的测试二进制、真实 hc.exe + 假 agent | 在 WSL 里运行；不进 `cargo test`；只删自己建的目录和终端 |
| 试点 | 人工（T3.6） | 真实 agent + 模型 | 用户批准后才做 |

每个子命令至少覆盖三种情况：成功路径、一条拒绝路径（exit 1 且有 `hint: `）、`--json` 的结构（如果该命令支持）。

### 5.2 隔离（不碰真实 home）

`Sandbox::new()` 创建一个 TempDir，在里面建 `home/`、`crew/`、`repo/`（`git init`）。之后启动的所有 `crew` 子进程都：

- `env_clear()` 后只放回 `PATH`，并设置 `HOME=<tmp>/home`、`CREW_HOME=<tmp>/crew`、`CREW_HC=<target>/debug/examples/fake-hc`、`FAKE_HC_LOG=<tmp>/hc.log`、`GIT_CONFIG_NOSYSTEM=1`、`GIT_CONFIG_GLOBAL=/dev/null`；
- `current_dir` 指向 `<tmp>/repo`。
- W1a 起 unix 上再设 `TMPDIR=<tmp>/tmp`（W1b 用它检查 Linux 不写提示文件）；Windows 上设 `TEMP`、`TMP`（提示文件落在沙箱里，§3.6），另加 `SystemRoot`、`USERPROFILE`、`PATHEXT`，`GIT_CONFIG_GLOBAL=NUL`；`crew` 和假 hc / 假 agent 的位置改为按 `current_exe()` 定位（§4.11）。

这样代码里的 `std::env::home_dir()` 拿到的也是临时 home（unix 读 `HOME`，Windows 读 `USERPROFILE`）。AGENTS.md 规定：集成测试只能通过 `Sandbox` 启动 crew，测试里不得直接调用 `Command::new(env!("CARGO_BIN_EXE_crew"))`。通用验收里的 `git grep` 可以机械检查这一条。

### 5.3 假 hc、假 agent

- `tests/fixtures/fake_hc.rs`（Rust `[[example]]`，构建为 `target/debug/examples/fake-hc`，Linux 与原生 Windows 共用）：把 argv 用 NUL 分隔追加到 `$FAKE_HC_LOG`，任意参数都能无损记录；每次调用之后再写一个分隔标记 `__CALL__`。第一个参数是 `run` 时，输出 `$FAKE_HC_RUN_REPLY`，默认是 `{"address":"t9","name":"<--name 的值>","state":"live"}`；是 `ls` 时，输出 `$FAKE_HC_LS_REPLY`，默认是 `{"terminals":[]}`；带 `--all` 且设了 `$FAKE_HC_LS_ALL_REPLY` 时输出它。是 `get <addr>` 时输出 `$FAKE_HC_GET_DIR/<addr>.json`，没有这个文件就 exit 1（§4.15）。设了 `FAKE_HC_EXIT` 就按它的值退出；同时设了 `FAKE_HC_EXIT_ON=<子命令>` 时只在该子命令上退出（W1b）。第一个参数是 `connect` 时（W1c）：逐行读 stdin 上的 JSON-RPC 请求，每行原样作为一个 NUL 分隔的记录追加在 argv 之后（读到 EOF 才写 `__CALL__`）；`hello` 回 `{}`，`terminal.run` 先发一条没有 id 的通知，再回 `$FAKE_HC_RUN_REPLY`（默认同 `run`，名字取 `params.name`），设了 `$FAKE_HC_RUN_ERROR` 时回 `{"error": <它的值>}`。
- 测试读 `hc.log`，按 NUL 切开，**断言完整 argv**，包括系统提示原文。不用“包含某子串”这类弱断言。
- `tests/fixtures/fake_agent.rs`（Rust `[[example]]`，构建为 `target/debug/examples/fake-agent`）：把 argv 用 NUL 分隔写到 `$FAKE_AGENT_LOG`，把环境写到 `$FAKE_AGENT_LOG.env`，把工作目录写到 `$FAKE_AGENT_LOG.cwd`，然后挂起 600 秒；`FAKE_AGENT_NO_WAIT` 非空时记录完就退出，退出码取 `FAKE_AGENT_EXIT`（前台交互模式的测试里 crew 会 exec 或 spawn 它）。`--append-system-prompt` / `--append-system-prompt-file` 后面是已存在的文件时（原生 Windows，§3.6），把内容复制到 `$FAKE_AGENT_LOG.prompt`，并在 stderr 打 `fake-agent: prompt <字节数> bytes fnv1a64=<十六进制>`。通过 `CREW_PI` 等变量注入。
- 两者由 W1a 从 POSIX sh 改写成 Rust，行为不变，另加 `FAKE_AGENT_EXIT`；W1c 起假 hc 再加 `connect`；见 §4.11 第 2、11 项。测试按 `current_exe()` 定位它们，单跑一个集成测试前要先 `cargo build --examples`。
- 由于 argv 拼接是 `run::plan()` 这个纯函数的结果，大多数断言在单元测试层完成；集成测试只验证“plan 的结果原样交给了 hc”。

### 5.4 端到端联调

放在 P3 末尾（T3.5），P5 末尾再做一次 MCP 握手（T5.4）。脚本必须：

- 使用独立的 `HC_SESSION` 和临时 XDG 目录；
- 只 kill、rm 自己启动的终端；
- 不 `hc server stop`；
- 不调用模型。

真实 agent 的试点（T3.6）由用户批准、Commander 主持，作为切换前的验收门槛。

### 5.5 发布前检查

`make release` 之前必须这些全部 exit 0：

```bash
make check-all              # 主 crate + 前端 + Windows 交叉 clippy + 桌面外壳
make i18n-release-check     # README.md 的英文译本不得过期（docs/i18n/README.md）
```

`i18n-release-check` 只看 `README.md` 第一行记的 `README.zh-CN.md` 哈希：它是安装入口，过期就不发。`docs/` 下只有中文，没有译本（DESIGN 第 21 条，2026-11-26）。
