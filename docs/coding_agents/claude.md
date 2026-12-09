# claude（Claude Code）

中文 | [English](en/claude.md)

> 最后核对：2026-12-09 / fix/doing-keep-on-done（`crew_doing` 的工具说明要求写在做的事、不写状态词、交付后不改，`crew accept` 不再摘 `crew.doing`：只核对代码与 `tests/cli_mcp.rs`、`tests/cli_accept.rs`，没跑真实 agent）；此前 2026-12-09 / fix/doing-language（`crew_doing` 的工具说明要求用任务的语言写 doing：只核对代码与 `tests/cli_mcp.rs`，没跑真实 agent）；此前 2026-12-03 / feat/report-tree（新增 MCP 工具 `crew_doing`，共 10 个：只核对代码与 `tests/cli_mcp.rs`，没跑真实 agent）；此前 2026-12-01 / feat/run-passthrough-v2（`crew run --task` 改名 `crew dispatch`、参数与输出不变；`crew run <员工> [参数…]` 把员工名之后的参数原样接在 agent argv 最后：只核对代码与集成测试的完整 argv，没跑真实 agent）；此前 2026-11-30 / feat/staff-effort（新增 profile 字段 `effort`：本机 pi 1.6、Claude Code 2.1、codex-cli 0.169.0 的 `--help` 与 codex 内置模型目录核对档位，`crew run --dry-run` 用临时 `HOME` / `CREW_HOME` 实测 argv，没让真实 agent 跑模型）；此前 2026-11-27 / `4980c8c` + feat/mcp-tool-exposure（`[mcp.*]` 新增可选 `toolExposure`：只核对代码与单测/集成测试，没跑真实 agent）；此前 2026-11-27 / `9d0c1b6` + feat/mcp-exposure（`[mcp.*]` 新增可选 `exposure`：只核对代码与单测/集成测试，没跑真实 agent）；此前 2026-11-27 / `689cd9e`（按 DESIGN 第 23 条、PLAN §4.22 删去第 23 条取消的功能和它的 MCP 工具，工具剩 9 个；写的是 §4.22 提交 1–4 合并后的行为，只对过 PLAN，没跑真实 agent）；此前 2026-11-26 / `8367dbf`（本机 Claude Code 2.1.329）。三家共通的机制见 [README](README.md)。

claude 是**尽力兼容**：功能和 pi 基本对齐，差别主要在 skill 经插件目录追加。

## 支持情况

| 功能 | 支持 | 说明 |
|---|---|---|
| 系统提示 | ✅ | `--append-system-prompt <文本>`；原生 Windows 上改用 `--append-system-prompt-file <临时文件>` |
| 首条消息（派活） | ✅ | argv 末尾 `-- "任务文件：<路径>\n\n<全文>"`（`--mcp-config` 等参数可接多个值，必须用 `--` 隔开） |
| 模型 | ✅ | `model` → `--model <值>` |
| 推理强度 | ✅ | `effort` → `--effort <档位>`（紧跟 `--model`）；Claude Code 2.1 接受 low..max，正是 crew 的五档 |
| 会话 ID | ✅ crew 预设 | `--session-id <uuid>`，同时写进 hc label `crew.session` |
| `crew revive` 接回 | ✅ | `--resume <id>`（真实 claude 上的接回**未实测**，只有假 agent 的 argv 测试） |
| 协作图 | ✅ | 不维护版本名单，只在坏行比例过高时报「⚠ 格式已变化」 |

**实测 argv**（`crew dispatch cl-dev --task task.md --dry-run`，长参数已省略）：

```text
hc run --bg --json --name cl-dev-proj --cwd <项目> \
  --label crew=1 --label crew.staff=cl-dev --label crew.project=<key> --label crew.session=<uuid> \
  -- /usr/bin/env PATH=… CREW_HOME=… CREW_STAFF=cl-dev \
  claude --session-id <uuid> \
     --append-system-prompt "## 成员规程 …（约 1500 字）" \
     --model opus \
     --plugin-dir <CREW_HOME>/cache/claude-plugin/cl-dev \
     --mcp-config '{"mcpServers":{"crew":{…},"docs":{…},"kanzo":{…}}}' \
     -- "任务文件：<任务文件>\n\n<任务全文>"
```

<details><summary>依据</summary>

- `src/agent/claude.rs`；测试 `agent::claude::tests::argv_exact`、`agent::claude::tests::session_args`、`agent::claude::tests::interactive_argv_exact`、`agent::claude::tests::windows_argv_uses_prompt_file_flag`；`tests/cli_revive.rs` 的 `revive_claude_and_codex_resume_args`。
- PLAN §3.4、§3.6、§4.15 风险。
</details>

## MCP 支持

- **记忆**：crew 用 `--mcp-config` 给这一个会话注册 `crew mcp`（名字 `crew`，身份用启动参数 `--staff <员工>` 固定），员工看到 `crew_profile`、`crew_mem_list`、`crew_mem_search`、`crew_mem_get`、`crew_mem_add`、`crew_mem_update`、`crew_mem_retire`、`crew_mem_undo`、`crew_mem_log`、`crew_doing` 十个工具（`crew_doing` 改自己终端的「在干什么」标签，短语用任务的语言写；写在做的事，不写「已完成」「等待评审」这类状态词，交付后保持最后一句，不要改（用户 2026-12-09））。员工会话里 `crew` 命令行只读（DESIGN 第 22 条），写记忆只能用这些工具。
- **员工额外 MCP** 并进同一份 `--mcp-config` JSON：stdio 服务器写 `command` / `args` / `env`，HTTP 服务器写 `"type":"http"`、`url`、`headers`。实测：

  ```json
  {"mcpServers":{
    "crew":{"command":"<crew 绝对路径>","args":["mcp","--staff","cl-dev"],"env":{"CREW_HOME":"…"}},
    "docs":{"type":"http","url":"http://127.0.0.1:9000/mcp","headers":{}},
    "kanzo":{"command":"kanzo-mcp","args":["--stdio"],"env":{"KANZO_PROFILE":"dev"}}}}
  ```

- `--mcp-config` 是**追加**的：你在 `~/.claude.json`、项目 `.mcp.json` 里配的 MCP 照常加载。
- crew 不改 claude 的工具权限；MCP 工具第一次调用要不要你批准，由 claude 自己的权限设置决定（**未实测**）。
- `[mcp.*]` 的 `exposure`、`toolExposure` 是 pi 专用字段，claude 没有对应概念：crew 不写进 `--mcp-config`，也不报错（测试 `agent::tests::claude_and_codex_ignore_exposure`）。
- `env`、`headers` 里的 `${VAR}` 是否由 claude 展开：**未实测**，crew 原样传。

<details><summary>依据</summary>

- `src/agent/claude.rs` 的 MCP 配置生成；测试 `agent::claude::tests::mcp_config_registers_crew_with_identity_and_home`、`agent::claude::tests::extra_mcp_in_config_json`。
- 工具列表：`src/mcp/tools.rs`、QUESTIONS Q12；身份：`src/cli/mcp.rs`。PLAN §3.5。
</details>

## skill 支持

- **固定 skill 支持，追加式。** crew 每次上岗重建一个插件目录 `<CREW_HOME>/cache/claude-plugin/<员工>/`（`.claude-plugin/plugin.json` 名为 `crew-<员工>`，`skills/` 下是员工的 skill；Linux / macOS / WSL 用软链，原生 Windows 复制），用 `--plugin-dir` 加载。
- claude 自己扫描的是 `~/.claude/skills`；那里已有的 skill 不放进插件目录。上面实测里 `code-review`（在 `~/.agents/skills`）和 `my-check` 都进了插件目录。
- claude 没有「隐藏用户级 skill」的参数，员工能看到你所有的用户级 skill。
- 同名覆盖的警告规则同 [README](README.md#固定-skill三家共用的规则)。

<details><summary>依据</summary>

- DESIGN 第 11 条；`src/agent/claude.rs` 的插件目录生成；测试 `agent::claude::tests::plugin_dir_layout`、`agent::claude::tests::plugin_dir_copies_skills_on_windows`、`agent::tests::native_skill_dirs_per_agent`。
</details>

## 局限性

- `crew agents` 里 `runtime_changes=no`：claude 不支持运行中改提示或工具；crew 本来也只在启动时注入一次。
- 插件里的 skill 名必须是合法名字，否则 `crew run` 报错拒绝启动。
- 会话文件目录固定为 `~/.claude/projects/`，设置了 `CLAUDE_CONFIG_DIR` 时 `crew revive` 和协作图找不到会话。
- 协作图没有版本名单：claude 改了会话格式但字段仍齐全时，不会提示，只是连线可能变少。
- 原生 Windows 上的真实 claude 上岗**未实测**；claude 的 `.exe` 需要在 `PATH` 上或用 `CREW_CLAUDE` 指定。

<details><summary>依据</summary>

- `src/agent/mod.rs` 的 `capability`、`src/agent/session.rs` 的 `session_file`；`src/flow/reader.rs` 的格式变化判断；DESIGN「以后再说」。
</details>

## 注意事项

- **首次进目录的信任确认**：claude 第一次在某个项目目录启动时可能停在「是否信任此文件夹」的确认上，crew 不加跳过参数。派活后先 `hc read <地址>` 看一眼，停在确认上就处理掉，别重发任务（**未在本次核对中实测**，依据是 teamup 手册「派活之后」的经验条目）。
- 系统提示和 `--mcp-config` 的 JSON 都在 argv 里，`ps` 可见；MCP 配置里的 token 会原样出现，crew 不检查也不拦（2026-11-25 用户决定），要保密就让服务器从自己的配置或调用方环境里取。
- 别把 `--model`、`--effort`（用 `effort` 字段）、`--plugin-dir`、`--mcp-config`、`--resume`、`--continue` 等写进 `profile.toml` 的 `args`，会被拒绝启动。
- 不要手改 `<CREW_HOME>/cache/claude-plugin/` 下的内容，每次上岗都会重建。
