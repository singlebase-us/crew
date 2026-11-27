> PLAN §0 在 2026-11-27 瘦身前的原文（基于 `bbd4ddd`），原样保留作历史记录：不再维护，里面的路径、测试名、行号可能已经过时。现行契约见 `docs/PLAN.md` §0。

## 0. 现状与前提

骨架实测（2026-11-22，提交 `ee1f219`，证据见投递目录 `artifacts/baseline-before.txt`）：

| 检查 | 结果 |
|---|---|
| `cargo build` | exit 0（1 个 dead_code 警告） |
| `cargo test` | exit 0，4 个测试（`profile::tests::*`） |
| `cargo clippy --all-targets -- -D warnings` | **exit 101**：`Profile` 的 `model`、`reviews_to`、`args` 未读 |
| `cargo fmt --check` | **exit 1**：`src/main.rs`、`src/profile.rs` 有 7 处差异 |

所以第一个任务（T1.1）要先把 fmt/clippy 修绿，后面每个任务的通用验收才能成立。

外部工具实测版本：hc 0.1.21、pi 1.6.0、claude 2.1.329、codex-cli 0.169.0、rustc 1.94.1、git 2.43.0。原生 Windows（W0，2026-11-23）：hc.exe 0.1.22；pi、claude、codex 都没装（用户决定不装，§4.11）。

影响设计的实测事实（`--help` 原文存在投递目录 `artifacts/`）：

- **hc**：`hc run [--bg] [--json] [--name] [--cwd] [--label K=V]... [--] <argv...>`。CLI **没有**传环境变量的参数。名字只能是 1–32 个 `a-z 0-9 - _`。codex 必须带 `--no-daemon`。
- **teamup 历史上岗**：全部 9 个员工的 command 都套了 `env PATH=...`，23 次上岗的 `first_message.sent` 全是 `null`（`artifacts/teamup-sent-stats.txt`）。也就是说，套了 `env` 后 hc 不跟踪首条消息，任务只是作为 agent 的位置参数传进去。这条路径已经实际跑通，但 hc 的“首条任务”语义没有生效，见 Q13。
- **pi**：有 `--append-system-prompt <text>`（可多次；参数是已存在的文件路径时读文件内容）、`--model provider/id[:thinking]`、`--no-skills`、`--skill <path>`、`--` 之后是消息（`@` 开头当文件）。MCP 只读 `~/.pi/agent/mcp.json` 和受信任项目的 `.pi/mcp.json`，**不能按会话传 MCP 配置**（Q11）。
- **claude**：有 `--append-system-prompt <prompt>`、`--append-system-prompt-file <path>`（2.1.329 二进制的参数表里有，读取时机未实测，§3.6）、`--model`、`--plugin-dir <path>`（可多次）、`--mcp-config <json或文件>`、`--strict-mcp-config`；**没有**屏蔽用户级 skill 的参数，只有 `--disable-slash-commands`（会把所有 skill 都关掉）。
- **codex**：`-c key=value` 的值先按 TOML 解析，解析失败才当原文；`-m` 指定模型。0.169 二进制里能找到 `developer_instructions` 和 `mcp_servers` 两个配置键（`artifacts/env-facts.txt`）。
- **Linux**：单个 argv 字符串上限 `MAX_ARG_STRLEN` = 32 × 4096 = 131072 字节，总量 `ARG_MAX` = 2 MiB。只有原生 Windows 上的 pi、claude 把系统提示写成文件（§3.6），其余情况仍走 argv，所以必须设上限（Q3）。
- **原生 Windows**（W0 报告 `/home/p3g4s/crew-rs-runs/w0-windows-hc/report.md`）：整条命令行 32767 个 UTF-16 码元，单参数实测 CLI 32524 字符、`hc connect` 的 `terminal.run` 32648 字符，两条通道一样受限；`hc run` 没有 `--env`，子进程只继承 hc core 的环境、不继承调用 hc 的客户端，`hc connect` 的 `terminal.run` 能带 `env` 对象；`hc kill` 后 Linux 是 `signal: 1, exit_code: null`，Windows 是 `signal: null, exit_code: 1`；`hc ls --json` 多一个顶层 `machines` 字段，连上 WSL core 后还会列出 `address` 为 `wsl/…` 的远端终端；npm 装的 agent 是 `.cmd` 包装，要经 cmd.exe（命令行 8191 字符、参数不能含换行）；codex 没有读提示文件的参数。交叉 `cargo check --target x86_64-pc-windows-gnu` 在 `a30ca0b` 和 `1d8008e` 上都是同样 3 个编译错误（§4.11）。
- **Rust**：`std::fs::File::lock` / `try_lock` 在 1.89 稳定，和 `Cargo.toml` 的 `rust-version = "1.89"` 一致，文件锁不需要额外 crate。
