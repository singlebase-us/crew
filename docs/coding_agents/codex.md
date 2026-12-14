# codex（Codex CLI）

中文 | [English](en/codex.md)

> 最后核对：2026-12-14 / `89b6cdd` + feat/codex-yolo（codex-cli 0.177.4，核对默认权限、透传参数和选项冲突，未运行模型）；此前 2026-12-01 / feat/run-passthrough-v2（`crew run --task` 改名 `crew dispatch`、参数与输出不变；`crew run <员工> [参数…]` 把员工名之后的参数原样接在 agent argv 最后：只核对代码与集成测试的完整 argv，没跑真实 agent）；此前 2026-11-30 / feat/staff-effort（新增 profile 字段 `effort`：本机 pi 1.6、Claude Code 2.1、codex-cli 0.169.0 的 `--help` 与 codex 内置模型目录核对档位，`crew run --dry-run` 用临时 `HOME` / `CREW_HOME` 实测 argv，没让真实 agent 跑模型）；此前 2026-11-27 / `4980c8c` + feat/mcp-tool-exposure（`[mcp.*]` 新增可选 `toolExposure`：只核对代码与单测/集成测试，没跑真实 agent）；此前 2026-11-27 / `9d0c1b6` + feat/mcp-exposure（`[mcp.*]` 新增可选 `exposure`：只核对代码与单测/集成测试，没跑真实 agent）；此前 2026-11-27 / `689cd9e`（按 DESIGN 第 23 条、PLAN §4.22 删去第 23 条取消的功能和它的 MCP 工具，工具剩 9 个；写的是 §4.22 提交 1–4 合并后的行为，只对过 PLAN，没跑真实 agent）；此前 2026-11-26 / `3b1f13d`（本机 codex-cli 0.169.0）。三家共通的机制见 [README](README.md)。

codex 是**尽力兼容**，限制最多：不能按会话追加 skill，不能预设会话 ID，原生 Windows 上受命令行长度限制。只在员工不需要私有 skill 时选它。

## 支持情况

| 功能 | 支持 | 说明 |
|---|---|---|
| 系统提示 | ✅ | `-c developer_instructions="<文本>"`（TOML 字符串转义）；原生 Windows 上**也**放在 argv 里 |
| 首条消息（派活） | ✅ | argv 末尾 `-- "任务文件：<路径>\n\n<全文>"`（`-i/--image` 可接多个值，必须用 `--` 隔开） |
| 模型 | ✅ | `model` → `-m <值>` |
| 推理强度 | ✅ 依模型 | `effort` → `-c model_reasoning_effort="<档位>"`（紧跟 `-m`）；codex-cli 0.169.0 内置模型目录里 11/12 个模型支持 low..max，gpt-5.5 只到 xhigh，crew 五档都放行，模型不支持时由 codex 自己报错 |
| 会话 ID | ❌ 不能预设 | codex 没有指定会话 ID 的参数；hc label 里没有 `crew.session` |
| `crew revive` 接回 | ⚠ 部分 | 按 cwd + 时间在 `~/.codex/sessions/` 找到会话就 `codex resume <id>`；找不到就 `codex resume --last` |
| 独立进程 | ✅ | 总是加 `--no-daemon`，让 codex 作为独立进程跑，hc 才能跟踪它 |
| 协作图 | ✅ | 认得 `codex 0.169.x`、`0.170.x` |

**默认权限**：新会话和接回会话都默认启用 YOLO（`--dangerously-bypass-approvals-and-sandbox`），跳过命令审批并关闭 Codex 沙箱。员工可用当前系统用户的权限操作工作区外的文件。只在可信且已隔离的环境中使用。

crew 在 `--no-daemon` 之后、员工的 `profile.args` 之前添加该参数。若 `profile.args` 或 `crew run` 透传参数中有以下任一设置，crew 就不加默认 YOLO：

- 上述长参数或别名 `--yolo`、`-a` / `--ask-for-approval`、`--approve-for-me`、`-s` / `--sandbox`。旧版的 `--full-auto` 也会触发这条例外，但 codex-cli 0.177.4 已不接受该参数。
- 通过 `-c` / `--config` 显式指定 `approval_policy` 或 `sandbox_mode`，例如 `-c approval_policy=never`、`--config=sandbox_mode=read-only`。

仅在 `-p` / `--profile` 选择的配置档或 `~/.codex/config.toml` 中设置这两项时，默认 YOLO 会覆盖它们。需要限制写入并按需审批时，可设 `args = ["-s", "workspace-write", "-a", "on-request"]`。

**显式覆盖时的实测 argv**（`crew dispatch cx-dev --task task.md --dry-run`，`profile.toml` 里 `args = ["-a", "never"]`，长参数已省略）：

```text
hc run --bg --json --name cx-dev-proj --cwd <项目> \
  --label crew=1 --label crew.staff=cx-dev --label crew.project=<key> \
  -- /usr/bin/env PATH=… CREW_HOME=… CREW_STAFF=cx-dev \
  codex -c developer_instructions="## 成员规程\n\n…（约 1600 字）" \
     -c mcp_servers.crew.command="<crew 绝对路径>" \
     -c mcp_servers.crew.args=["mcp", "--staff", "cx-dev"] \
     -c mcp_servers.crew.env.CREW_HOME="…" \
     -c mcp_servers.crew.default_tools_approval_mode="approve" \
     -c mcp_servers.kanzo.command="kanzo-mcp" \
     -c mcp_servers.kanzo.args=["--stdio"] \
     -c mcp_servers.kanzo.env.KANZO_PROFILE="dev" \
     -c mcp_servers.docs.url="http://127.0.0.1:9000/mcp" \
     -m gpt-5 --no-daemon -a never \
     -- "任务文件：<任务文件>\n\n<任务全文>"
```

接回时 `resume <id>` 或 `resume --last` 放在所有参数最前面（`codex resume` 子命令接受同样的 `-c`、`-m`、`--no-daemon`）。

<details><summary>依据</summary>

- `src/agent/codex.rs`；测试 `agent::codex::tests::argv_exact_has_no_daemon`、`agent::codex::tests::resume_args`、`agent::codex::tests::developer_instructions_toml_roundtrip`、`agent::codex::tests::interactive_argv_exact`、`agent::codex::tests::find_session_by_cwd_and_time`。
- revive：PLAN §4.15；`tests/cli_revive.rs` 的 `revive_claude_and_codex_resume_args`。
</details>

## MCP 支持

- **记忆**：crew 用一组 `-c mcp_servers.crew.*` 给这一个会话注册 `crew mcp`，工具和 claude 一样是 `crew_profile`、`crew_mem_*`。员工会话里 `crew` 命令行只读（DESIGN 第 22 条）。实测（codex-cli 0.169.0，`--sandbox workspace-write`，`CREW_HOME` 在可写目录外）：shell 里 `touch <CREW_HOME>/x` 报 `Read-only file system`，经 MCP 调 `crew_mem_add` 写入成功——MCP 服务器不在 codex 的命令沙箱里。
- **审批**：YOLO 下无需单独放行 crew 工具。crew 仍保留 `mcp_servers.crew.default_tools_approval_mode="approve"`，以便显式指定 `-a never` 时仍可调用 `crew_mem_*`。这项配置只作用于当前会话的 crew 服务器。
- **员工额外 MCP**：每个字段一个 `-c`。stdio 写 `command`、`args`、`env.<变量>`；HTTP 写 `url`、`http_headers.<头>`。crew **不**给额外服务器放行审批——员工用 `-a never` 时，额外服务器的工具调用会被 codex 拒绝（由上面的试点报错推断，**未对额外服务器实测**）。需要用的话，让员工在可以审批的模式下运行，或在 codex 自己的 `config.toml` 里为该服务器设审批（会对所有 codex 会话生效）。`[mcp.*]` 的 `exposure`、`toolExposure` 是 pi 专用字段，crew 不为它生成 `-c`，也不报错（测试 `agent::tests::claude_and_codex_ignore_exposure`）。
- `-c` 是**追加/覆盖**同名键：你在 `~/.codex/config.toml` 里配的其他 `mcp_servers` 照常加载；同名的会被 crew 的值覆盖。
- `${VAR}` 是否由 codex 展开：**未实测**，crew 原样传。

<details><summary>依据</summary>

- `src/agent/codex.rs` 的 MCP 参数生成及其注释（审批放行的原因）；测试 `agent::codex::tests::mcp_args_toml_parse`、`agent::codex::tests::extra_mcp_overrides_toml_parse`；`src/agent/mod.rs` 的 `base_note`。
- PLAN §3.5。
</details>

## skill 支持

- **不能按会话追加 skill**（`crew agents` 里 `fixed_skills=no`）。codex 只认它自己扫描的 `~/.agents/skills` 和 `~/.codex/skills`，没有参数能多加一个目录。
- 所以 crew 对 codex 员工**只校验**：员工的每个 skill（`profile.toml` 的 `skills` 和员工私有 `skills/` 目录里的）都必须已经在这两个目录里（按真实路径比较，skillshare 的软链算同一份）。不在的话 `crew run` 拒绝启动（exit 1），`crew lint` 报告。实测：

  ```text
  staff/cx-bad/profile.toml: codex cannot load skill my-check ($S/extra/my-check): codex only discovers skills in $S/h/.agents/skills, $S/h/.codex/skills; hint: put this skill into one of the directories above (e.g. sync it to ~/.agents/skills with skillshare), or remove it from skills in profile.toml / the staff-private skills/ directory, or switch the staff to pi / claude
  ```

- 这意味着 codex 员工**没有真正私有的 skill**：放进 `~/.agents/skills` 的 skill，所有 codex（以及 pi）会话都看得到。

<details><summary>依据</summary>

- DESIGN 第 11 条；`src/launch/run.rs`（`!kind.fixed_skills()` 时有 `split.pass` 就拒绝）；`src/config/skills.rs` 的 `unloadable`；`src/lint.rs`；测试 `agent::tests::table_marks_codex_without_fixed_skills`、`agent::tests::native_skill_dirs_per_agent`。
</details>

## 局限性

- **不能预设会话 ID。** `crew revive` 靠在 `~/.codex/sessions/` 里找「cwd 相同、开始时间在终端创建前 5 秒到后 10 分钟之间」的最早一个会话；同一目录里短时间内起了多个 codex 时可能接错。找不到时退回 `codex resume --last`（同 cwd 最近一次会话），stderr 有说明。接回后用 `hc read` 确认接的是对的对话。真实 codex 上的 `resume --last -- <消息>` **未实测**。
- 会话目录固定为 `~/.codex/sessions/`，设置了 `CODEX_HOME` 时 `crew revive` 和协作图找不到会话。
- 协作图只认 `cli_version` 以 `0.169.` 或 `0.170.` 开头的会话文件；更新的 codex 只要字段齐全照常画，缺字段时显示「⚠ 格式已变化」。
- **原生 Windows 上系统提示不能走文件。** 整条命令行超过 30000 个 UTF-16 码元时 crew **拒绝上岗**（exit 1），**不截断**，报错按「系统提示 / 首条消息 / MCP 配置 / 其他」列出各段大小，提示精简记忆或改在 WSL2 里运行。记忆一多就容易超，建议 codex 员工在 WSL2 里跑。`crew agents --json` 在原生 Windows 上的 `note` 末尾会提醒这一点。
- 原生 Windows：npm 装的 `codex.cmd` 不能用，需用 `CREW_CODEX` 指向原生 `.exe`；真实 codex 在原生 Windows 上上岗**未实测**。

<details><summary>依据</summary>

- `src/agent/codex.rs` 的 `find_session`、`session_file`（会话定位，PLAN §4.15）。
- `src/launch/cmdline.rs` 的 `WINDOWS_CMDLINE_BUDGET`（30_000）、`check_cmdline_budget`；测试 `launch::cmdline::tests::codex_prompt_over_windows_budget_refused_with_hint`、`launch::cmdline::tests::codex_prompt_within_windows_budget_allowed`、`agent::tests::codex_note_mentions_budget_only_on_windows`；DESIGN 第 16 条。
</details>

## 注意事项

- **首次进目录的信任确认**：codex 第一次在某个项目目录启动时可能停在信任确认上，crew 不加跳过参数。派活后先 `hc read <地址>` 看一眼（**未在本次核对中实测**，依据是 teamup 手册「派活之后」的经验条目）。
- `-a never` 这类审批 / 沙箱参数可以写在 `profile.toml` 的 `args` 里（会取消默认 YOLO）；`--model`、`-m`、`--no-daemon`、`developer_instructions`、`model_reasoning_effort`（用 `effort` 字段）、`--resume` 等由 crew 控制，写了会被拒绝启动。用 `crew hire` 加以 `-` 开头的参数时要写成 `--arg=-a --arg=never`（`--arg -a` 会被当成另一个选项）。
- 系统提示和 MCP 配置都在 argv 里，任何平台上都可以用 `ps` 看到。
- 别指望在岗的 codex 员工看到你刚改的记忆：只在启动时注入一次。
