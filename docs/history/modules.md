> PLAN §1 在 2026-11-27 瘦身前的旧路径对照表（基于 `0d7c74e`），原样保留作历史记录：不再维护，里面的路径、测试名、行号可能已经过时。现行契约见 `docs/PLAN.md` §1。

旧路径 → 新路径（§3–§4.17 的历史小节仍写旧路径）：

| 旧 | 新 |
|---|---|
| `src/home.rs`、`project.rs`、`fsutil.rs`、`secrets.rs`、`version.rs`、`random.rs`、`sys.rs` | `src/infra/` 下同名文件 |
| `src/config.rs` | `src/config/mod.rs` |
| `src/mcpconf.rs`（`crate::mcpconf`） | `src/config/mcp.rs`（`crate::config::mcp`） |
| `src/skills.rs` | `src/config/skills.rs` |
| `agent::MCP_SERVER_NAME` | `config::mcp::MCP_SERVER_NAME` |
| `src/profile.rs`、`src/hire.rs` | `src/staff/profile.rs`、`src/staff/hire.rs` |
| `src/staff.rs` | 领域查询 → `src/staff/mod.rs`；`*_json` 与 `json_error` 等 → `src/view/mod.rs` |
| `src/memory.rs` | `src/memory/mod.rs`（模型）+ `src/memory/ops.rs`（写操作，`memory::add` 等路径不变） |
| `src/memlog.rs`（`crate::memlog`） | `src/memory/log.rs`（`crate::memory::log`） |
| `src/hc.rs`、`src/instances.rs` | `src/hc/`、`src/hc/instances.rs` |
| `src/run.rs`、`run::NAME_MAX` 与实例命名 | `src/launch/run.rs`、`src/launch/naming.rs` |
| `src/prompt.rs`、`promptfile.rs`、`revive.rs` | `src/launch/` 下同名文件 |
| `src/staff_edit.rs` | `src/manage.rs` |
| `src/markdown.rs` | `src/view/markdown.rs` |
| `src/flow.rs` | `src/flow/`：`nodes.rs`（`node_set`）、`graph.rs`（`graph`）、`activity.rs`、`reader.rs`、`locate.rs`、`resolve.rs`，测试在 `src/flow/tests.rs` |
| `src/agent/mod.rs` 的 `probe_version`、PATH 查找（`windows_lookup`、`is_executable`）、脚本包装拒绝 | `src/agent/binary.rs` |
| `src/agent/mod.rs` 的 `Prompt`、`Ctx`、`Launch`、`launch()`、`ENV_PROGRAM`、`base` | `src/agent/argv.rs` |
| `src/agent/mod.rs` 的 `FORBIDDEN_ARGS`、`ArgPart`、`arg_parts`、`forbidden_arg` | `src/agent/reserved.rs` |
| `src/agent/mod.rs` 的 `Session`、`is_session_id`、`session_from_argv`、在目录里找会话文件（`session_file`） | `src/agent/session.rs`（`AgentKind::native_skill_dirs`、能力表仍在 `src/agent/mod.rs`） |
| `src/run.rs` 的 `launch()`、`foreground()`、提示文件写删 | `src/launch/exec.rs` |
| `src/run.rs` 的 Windows 命令行预算（`windows_cmdline`、`check_cmdline_budget`） | `src/launch/cmdline.rs` |
| `src/serve/mod.rs` 的员工接口、请求体解析、`Reply` 与静态资源（`include_str!`） | `src/serve/staff_api.rs`、`src/serve/body.rs`、`src/serve/reply.rs` |
