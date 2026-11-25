# pi

中文 | [English](en/pi.md)

> 最后核对：2026-11-26 / `e69fb05`（本机 pi 1.6.0）。三家共通的机制见 [README](README.md)。

pi 是 crew 的**一等公民**：每个功能都先在 pi 上设计和实测。拿不准就选它。

## 支持情况

| 功能 | 支持 | 说明 |
|---|---|---|
| 系统提示 | ✅ | `--append-system-prompt <文本>`；原生 Windows 上传临时文件路径（pi 发现参数是已存在的文件就读文件） |
| 首条消息（派活） | ✅ | argv 末尾 `-- "任务文件：<路径>\n\n<全文>"` |
| 模型 | ✅ | `profile.toml` 的 `model` → `--model <值>` |
| 会话 ID | ✅ crew 预设 | `--session-id <uuid>`，同时写进 hc label `crew.session` |
| `crew revive` 接回 | ✅ | `--session <id>` |
| 状态上报 | ✅ | 额外注入环境变量 `PI_PROGRAM_STATUS=1`，pi 会向 hc 报告「工作中 / 空闲」，`hc wait` 才能等到它空闲 |
| 协作图 | ✅ | 认得 `pi session v3` |

**实测 argv**（`crew run pi-dev --task task.md --dry-run`，临时 `HOME` / `CREW_HOME`，长参数已省略）：

```text
hc run --bg --json --name pi-dev-proj --cwd <项目> \
  --label crew=1 --label crew.staff=pi-dev --label crew.project=<key> --label crew.session=<uuid> \
  -- /usr/bin/env PATH=… CREW_HOME=… CREW_STAFF=pi-dev PI_PROGRAM_STATUS=1 \
  pi --session-id <uuid> \
     --append-system-prompt "## 成员规程 …（约 1500 字）" \
     --model prov/m1 \
     --skill <CREW_HOME>/staff/pi-dev/skills/notes \
     -e <CREW_HOME>/cache/pi-extension/pi-dev.js \
     -- "任务文件：<任务文件>\n\n<任务全文>"
```

前台交互模式（不带 `--task`）以 `/usr/bin/env` 开头，没有 `--session-id`，也没有 `--` 和首条消息。

<details><summary>依据</summary>

- `src/agent/pi.rs`；测试 `agent::pi::tests::argv_exact`、`agent::pi::tests::session_args`、`agent::pi::tests::message_after_double_dash`、`agent::pi::tests::windows_argv_uses_prompt_path`。
- DESIGN 第 7 条、PLAN §3.4、§4.15。
- 实测：本次核对用假 agent + `--dry-run`，见核对报告。
</details>

## MCP 支持

- **记忆和交接不走 MCP。** pi 没有「只对这一个会话注册 MCP 服务器」的启动参数，全局注册又会让你所有的 pi 会话都拉起 `crew mcp`，所以 crew 不给 pi 注册 `crew mcp`。员工按系统提示里的写法用命令行：

  ```text
  <crew 绝对路径> mem pi-dev add "<一句话>" [--project <项目根>]
  <crew 绝对路径> handoff pi-dev --from <交接文件> [--cwd <项目目录>]
  ```

  身份来自上岗时注入的 `CREW_STAFF`。
- **员工额外 MCP**（`config.toml` 的 `[mcp.*]`、员工私有 `mcp.toml`、profile 的 `mcp = [...]`）：crew 每次上岗重写一个 pi 扩展 `<CREW_HOME>/cache/pi-extension/<员工>.js`，用 `-e` 加载。扩展里每个服务器一行 `pi.registerMcpServer(...)`，只对这次会话生效。实测生成的内容：

  ```js
  // crew 为员工 pi-dev 生成的额外 MCP 扩展：每次上岗重写，不要手改。
  pi.registerMcpServer("kanzo", {"command":"kanzo-mcp","args":["--stdio"],"env":{"KANZO_PROFILE":"dev"}});
  pi.registerMcpServer("docs", {"url":"http://127.0.0.1:9000/mcp"});
  ```

  员工没有额外 MCP 时不传 `-e`，旧的扩展文件会被删掉。
- 你在 `~/.pi/agent/mcp.json`（和受信任项目的 `.pi/mcp.json`）里配的 MCP 照常生效，crew 不改它。
- `env`、`headers` 里的 `${VAR}` 由 pi 展开（pi 1.6 文档写明；crew 原样传）。

<details><summary>依据</summary>

- DESIGN 第 8 条、QUESTIONS Q11（方案 C：pi 用 CLI）；`src/agent/mod.rs` 的 `AgentKind::memory_tool`、`base_note`；`prompts/protocol.md` 的「记忆」节。
- 扩展：`src/agent/pi.rs`；测试 `agent::pi::tests::extension_flag_after_skills`、`agent::pi::tests::extension_file_registers_servers`。PLAN §3.5。
- pi 1.6 自带文档 `docs/mcp.md`（`registerMcpServer` 只作用于当前会话；`${VAR}` 展开）。
</details>

## skill 支持

- **固定 skill 完整支持，追加式。** 员工的 skill（`profile.toml` 的 `skills`、员工私有 `skills/`）里，pi 自己发现不了的每个传一个 `--skill <目录>`；crew 不传 `--no-skills`，你的用户级 skill 员工照样看得到。
- pi 自己会扫描 `~/.pi/agent/skills` 和 `~/.agents/skills`，这两处已有的 skill crew 不再传（上面实测里 `code-review` 在 `~/.agents/skills`，所以 argv 里没有它）。
- 同名但不是同一份的 skill 会被 pi 自带的那份覆盖，`crew run` 在 stderr 警告、`crew lint` 报告（示例见 [README](README.md#固定-skill三家共用的规则)）。

<details><summary>依据</summary>

- DESIGN 第 11 条；`src/agent/mod.rs` 的 `native_skill_dirs`；`src/config/skills.rs` 的 `split_native`、`shadowed_message`；测试 `agent::tests::native_skill_dirs_per_agent`、`config::skills::tests::split_native_by_name`。
</details>

## 局限性

- 记忆、交接只能用命令行，员工的 MCP 工具列表里看不到 `crew_mem_*`。
- `crew agents` 的 `runtime_changes=yes` 只说明 pi 有扩展机制；crew 没有用它在运行中改提示或工具，记忆、交接只在启动时注入一次。
- 会话文件目录固定为 `~/.pi/agent/sessions/`，设置了 `PI_CODING_AGENT_SESSION_DIR` 时 `crew revive` 和协作图都找不到会话。
- 协作图只认 `pi session v3`；pi 升级会话格式后可能显示「⚠ 格式已变化」，需要更新 crew。
- 原生 Windows：npm 装的 `pi.cmd` 不能用，需用 `CREW_PI` 指向原生 `.exe`；真实 pi 在原生 Windows 上上岗**未实测**。

<details><summary>依据</summary>

- `src/agent/session.rs` 的 `session_file`、`src/agent/binary.rs` 的 `windows_lookup`、`script_refused`；`src/agent/transcript/pi.rs` 的 `KNOWN_VERSIONS`；DESIGN「以后再说」。
</details>

## 注意事项

- 系统提示在 argv 里，`ps` / `/proc/<pid>/cmdline` 可见，别往档案、记忆、交接里放秘密。
- 别把 `--model`、`--skill`、`--session-id`、`--append-system-prompt` 等写进 `profile.toml` 的 `args`，会被拒绝启动（完整列表见 [README](README.md#profileargs-里不能写的参数)）。
- 不要在 pi 的全局 MCP 配置里放只给某个员工用的服务器，放进 crew 的 `config.toml` 或员工的 `mcp.toml`。
- 不要手改 `<CREW_HOME>/cache/pi-extension/` 下的文件，每次上岗都会重写。
