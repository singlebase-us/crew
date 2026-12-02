# pi

中文 | [English](en/pi.md)

> 最后核对：2026-12-02 / docs/worktree-standard（worktree 改放项目根的 `.crew/worktrees/<slug>`、被 `.gitignore` 忽略（DESIGN 第 4 条），扩展的前缀匹配现在命中主仓库那条；只改了「局限」里的一条描述，没跑真实扩展）；此前 2026-12-01 / feat/run-passthrough-v2（`crew run --task` 改名 `crew dispatch`、参数与输出不变；`crew run <员工> [参数…]` 把员工名之后的参数原样接在 agent argv 最后：只核对代码与集成测试的完整 argv，没跑真实 agent）；此前 2026-11-30 / feat/staff-effort（新增 profile 字段 `effort`：本机 pi 1.6、Claude Code 2.1、codex-cli 0.169.0 的 `--help` 与 codex 内置模型目录核对档位，`crew run --dry-run` 用临时 `HOME` / `CREW_HOME` 实测 argv，没让真实 agent 跑模型）；此前 2026-11-27 / refactor/slim（B3b：`crew run commander` 不再写嵌进二进制的扩展副本，Commander 模式只靠你装进 pi 的包；扩展本身没改，按 PLAN §4.20 与单测/集成测试核对，没跑真实 agent）；此前 2026-11-27 / `4980c8c` + feat/mcp-tool-exposure（`[mcp.*]` 新增可选 `toolExposure`：只核对代码与单测/集成测试，没跑真实 agent）；此前 2026-11-27 / `3a0a374` + feat/commander-mode-mcp（直接 `pi --commander` 注册 commander 的额外 MCP 服务器：本机 pi 1.6.1 实测，见下文 Commander 模式一节）；此前 2026-11-27 / `9d0c1b6` + feat/mcp-exposure（`[mcp.*]` 新增可选 `exposure`：只核对代码与单测/集成测试，没跑真实 agent）；此前 2026-11-27 / `689cd9e`（按 DESIGN 第 23 条、PLAN §4.22 删去第 23 条取消的功能和它的 MCP 工具，工具剩 9 个；写的是 §4.22 提交 1–4 合并后的行为，只对过 PLAN，没跑真实 agent）；此前 2026-11-27 / `ea7030b`（Commander 模式一节补「直接 `pi --commander`」与「不再注入 brief」：标「计划」的句子是 PLAN §4.20 第三步，尚未实现，其余描述仍是现状；`--commander` 吞消息一条只读了 pi 1.6.1 源码）；此前 `faf88ee`（Commander 模式一节：`crew brief` 按派活关系过滤、`--all`、`orphan`，只核对代码与单测，未用真实 pi 实测）；此前 `f6d14a6`（teamup 铁律注入）、`8367dbf` + `079dd2c`（本机 pi 1.6.1；自动加载、重复加载；记忆工具一节）。三家共通的机制见 [README](README.md)。

pi 是 crew 的**一等公民**：每个功能都先在 pi 上设计和实测。拿不准就选它。

## 支持情况

| 功能 | 支持 | 说明 |
|---|---|---|
| 系统提示 | ✅ | `--append-system-prompt <文本>`；原生 Windows 上传临时文件路径（pi 发现参数是已存在的文件就读文件） |
| 首条消息（派活） | ✅ | argv 末尾 `-- "任务文件：<路径>\n\n<全文>"` |
| 模型 | ✅ | `profile.toml` 的 `model` → `--model <值>` |
| 推理强度 | ✅ | `effort` → `--thinking <档位>`（紧跟 `--model`）；pi 1.6 接受 off..max，crew 只放 low..max 五档；`model` 带 `:<thinking>` 后缀时不能再写 `effort` |
| 会话 ID | ✅ crew 预设 | `--session-id <uuid>`，同时写进 hc label `crew.session` |
| `crew revive` 接回 | ✅ | `--session <id>` |
| 状态上报 | ✅ | 额外注入环境变量 `PI_PROGRAM_STATUS=1`，pi 会向 hc 报告「工作中 / 空闲」，`hc wait` 才能等到它空闲 |
| 协作图 | ✅ | 认得 `pi session v3` |

**实测 argv**（`crew dispatch pi-dev --task task.md --dry-run`，临时 `HOME` / `CREW_HOME`，长参数已省略）：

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

- **记忆走 MCP**（DESIGN 第 22 条）：crew 每次上岗重写一个 pi 扩展 `<CREW_HOME>/cache/pi-extension/<员工>.js`，用 `-e` 加载；扩展第一行用 `pi.registerMcpServer` 注册 `crew mcp --staff <员工>`（名字 `crew`，`"exposure":"direct"`），只对这次会话生效。员工看到的工具名是 `mcp__crew__crew_mem_add` 等（和 claude 同一组九个）。员工会话里 `crew` 命令行只读。
- **员工额外 MCP**（`config.toml` 的 `[mcp.*]`、员工私有 `mcp.toml`、profile 的 `mcp = [...]`）排在 `crew` 后面，每个服务器一行。生成内容示例（格式由测试 `cli_run::extra_mcp_pi_extension` 逐字核对）：

  ```js
  // MCP extension crew generated for staff member pi-dev: rewritten on every start, do not edit by hand.
  export default function (pi) {
    pi.registerMcpServer("crew", {"args":["mcp","--staff","pi-dev"],"command":"<crew 绝对路径>","env":{"CREW_HOME":"<CREW_HOME>"},"exposure":"direct"});
    pi.registerMcpServer("kanzo", {"command":"kanzo-mcp","args":["--stdio"]});
  }
  ```

- **为什么是 `"exposure":"direct"`**：pi 1.6 默认把 MCP 工具藏在 codemode 后面。实测（pi 1.6.1，`pi -p`）：默认暴露时 `crew_mem_add` 只能经 codemode 调到；`profile.args` 里有 `-ne`（`--no-extensions`）时内置 MCP 和 codemode 都不加载，扩展报 `MCP server "crew" is registered, but no loaded extension connects MCP servers`。所以 crew 用 `direct`，并在 `args` 有 `-ne` / `--no-extensions` 时补 `-e builtin:mcp`；两种情况下都实测写入成功。`--no-mcp` 会关掉全部 MCP，列入 `profile.args` 禁用参数。
- **额外服务器的 `exposure`**：额外服务器默认不写 `exposure`，pi 按 codemode 处理（只能在 codemode 脚本里调）。要让模型直接看到工具，在 `[mcp.<名字>]` 写 `exposure = "direct"`（也可 `deferred` / `hidden` / `codemode`），crew 原样写进 JSON，例如 `pi.registerMcpServer("kanzo", {"url":"http://localhost:4242/mcp","exposure":"direct"});`（测试 `cli_run::mcp_exposure_written_into_pi_extension`）。要按工具混用，再写 `toolExposure`（键是服务器的原始工具名或含 `*` 的模式，值同上四种），例如 `exposure = "deferred"` 加 `toolExposure = { search_code = "direct", "get_*" = "codemode", "delete_*" = "hidden" }` 写成 `"exposure":"deferred","toolExposure":{"search_code":"direct","get_*":"codemode","delete_*":"hidden"}`（测试 `cli_run::mcp_tool_exposure_written_into_pi_extension`）。pi 里精确名优先、模式按顺序首个匹配，crew 保持你在 TOML 里的书写顺序（不排序）；注意 JS 对象会把纯数字的键挪到最前，工具名别用纯数字模式。取值依据 pi 1.6 文档 `docs/mcp.md`「Control tool exposure」；未用真实 pi 实测。
- 你在 `~/.pi/agent/mcp.json`（和受信任项目的 `.pi/mcp.json`）里配的 MCP 照常生效，crew 不改它。
- `env`、`headers` 里的 `${VAR}` 由 pi 展开（pi 1.6 文档写明；crew 原样传）。

<details><summary>依据</summary>

- DESIGN 第 8、22 条、QUESTIONS Q11（末尾改写：pi 也走 MCP）；`src/agent/mod.rs` 的 `Agent::memory_tool`、`base_note`；`prompts/protocol.md` 的「记忆」节。
- 扩展：`src/agent/pi.rs`；测试 `agent::pi::tests::extension_flag_after_skills`、`agent::pi::tests::extension_file_registers_crew_then_extra_servers`、`agent::pi::tests::extension_file_always_has_crew_server`、`agent::pi::tests::no_extensions_flag_loads_builtin_mcp_back`。PLAN §3.5。
- pi 1.6 自带文档 `docs/mcp.md`（`registerMcpServer` 只作用于当前会话；`${VAR}` 展开）。
</details>

## skill 支持

- **固定 skill 完整支持，追加式。** 员工的 skill（`profile.toml` 的 `skills`、员工私有 `skills/`）里，pi 自己发现不了的每个传一个 `--skill <目录>`；crew 不传 `--no-skills`，你的用户级 skill 员工照样看得到。
- pi 自己会扫描 `~/.pi/agent/skills` 和 `~/.agents/skills`，这两处已有的 skill crew 不再传（上面实测里 `code-review` 在 `~/.agents/skills`，所以 argv 里没有它）。
- 同名但不是同一份的 skill 会被 pi 自带的那份覆盖，`crew run` 在 stderr 警告、`crew lint` 报告（示例见 [README](README.md#固定-skill三家共用的规则)）。

<details><summary>依据</summary>

- DESIGN 第 11 条；`src/agent/mod.rs` 的 `native_skill_dirs`；`src/config/skills.rs` 的 `split_native`、`shadowed_message`；测试 `agent::tests::native_skill_dirs_per_agent`、`config::skills::tests::split_native_by_name`。
</details>

## Commander 模式（crew 自带的 pi 扩展）

仓库的 `pi-extension/` 是一个 pi package，给 Commander 会话用（PLAN §4.20）。它不拦截工具；系统提示只加一个 section `crew_teamup`，内容是 crew 从 teamup 手册切出的铁律段（计划：直接 `pi --commander` 时再加 `crew_commander`，内容是 crew 预渲染的 Commander 系统提示，见下）。扩展由你自己装进 pi，crew 不写副本、不依仓库 checkout 之外的东西（`CREW_BIN` 之外的路径都由扩展从 `CREW_HOME` 推）。

- 装一次：`pi install <crew 仓库>/pi-extension`（写进你的 pi 设置），或者只在这一次加载：`pi -e <crew 仓库>/pi-extension`。以前 `crew run` 会给 Commander 员工自动写一份扩展副本，2026-11-27 起不再写——`crew run`（派活、前台交互、`crew revive`）只给 `role = "commander"` 的 pi 员工设 `CREW_BIN=<crew 的绝对路径>`（扩展调 `crew staff` / `crew brief` 用它），不追加 `-e`，也不写你的 pi 设置；铁律段读 `<CREW_HOME>/cache/pi-commander/teamup.md`。没装扩展的机器上 `crew run commander` 没有 Commander 模式。`role = staff` 的员工、claude / codex 都不加 `CREW_BIN`。
- 铁律段与 `crew` 路径：扩展读 `<CREW_HOME>/cache/pi-commander/teamup.md`（crew 预渲染时写，没有文件就不注入）；没有 `CREW_BIN` 时从 PATH 找 `crew`。没过 `crew run` 的会话同样没有 Commander 的档案、记忆，除非有预渲染文件（见下一条）。
- 直接 `pi --commander`（**计划**，PLAN §4.20 第三步，尚未实现）：扩展不调 crew 取提示，改读 crew 预渲染的文件。crew 在 Commander（`role = "commander"`）的档案、记忆经 CLI / MCP / 网页写入后，以及 `crew run` 它时，把系统提示渲染到 `<CREW_HOME>/cache/pi-commander/prompts/`（每个项目一份、外加一份不带项目的，目录是 `index.json`），和 `crew run` 用同一段拼装；Commander 的提示不含成员规程和「本次会话」段（`crew run commander` 也一样），规则只来自铁律段。进程里没有 `CREW_STAFF` 时，扩展在每次会话开始后第一次回合前读一次：按 cwd 选项目根最长匹配的那份（没有就用不带项目的），放进 section `crew_commander`，`teamup.md` 放进 `crew_teamup`。同一目录有两个可用的 commander、一个都没有、还没渲染过（提示跑 `crew prompt --write`）时提示一次、不注入 `crew_commander`。你在编辑器里直接改了 `PROFILE.md` 等文件、记忆到期或 crew 升级后，文件会过期：扩展不判断过期、照样注入旧内容，只有 `crew brief`（stderr 一行）、`crew lint`、`crew prompt` 会提示；跑 `crew prompt --write` 后 `/reload`。会话中途改了记忆，要到下一次会话开始（resume、`/reload`、新会话）才进系统提示。有 `CREW_STAFF`（经 `crew run` 上岗）时不读这些文件，只按上一条注入铁律段，不会重复。
- 直接 `pi --commander` 的额外 MCP 服务器（PLAN §4.20 第四步，本机 pi 1.6.1 实测）：`crew prompt --write`（及上面各写入点）把 commander 档案解析好的服务器写进 `index.json`（`mcp`，与 `crew run` 写进扩展的配置相同，含 `exposure`、`toolExposure`），扩展在 Commander 开着时对按 cwd 选出的那个 commander 逐个 `pi.registerMcpServer`：开局（`session_start`）注册的，第一次提问前 `direct` 工具已就绪；会话中途 `/commander on` 注册的立即开始连接，连上之后的回合才有工具（`pi -p` 里紧跟的下一条消息还没有）；`/commander off` 用 `pi.unregisterMcpServer` 注销，工具即不可达。不注册 `crew` 记忆服务器：直接模式下身份是人，用 CLI。改了 `config.toml` / 员工的 `mcp.toml` 后，`crew brief` 等报过期，跑 `crew prompt --write` 再 `/reload`。有 `CREW_STAFF` 时不注册（`crew run` 写的扩展已注册）。同名服务器在你的 `mcp.json` 里有定义时，pi 以文件为准。
- 重复加载：同一进程里只有第一份生效，后加载的那份什么都不注册。装过又手工 `-e` 一次、或 pi 从全局和项目设置各读一份时仍靠它。2026-11-26 前装的旧版本没有这道判断，两份都注册 `--commander`，pi 1.6.1 报 `Flag "--commander" conflicts with …` 后直接退出；把仓库更新到含这道判断的版本即可（`pi install` 本地路径是原地引用，不复制）。
- 开启：`/commander`（`/commander off`、`/commander status`），或启动时加 `--commander`。默认关闭。开关状态存在会话里，resume 后照旧。经 `crew run` 上岗、员工的 `role = "commander"` 时自动开启；`role = staff` 的员工会话里拒绝开启。
- 开启后：会话开始时把 `crew brief` 的结果（在岗员工、各自的任务和报告路径）作为一条消息放进上下文；状态栏显示 `Commander · N on duty`；压缩时摘要开头固定是当时的 `crew brief`，其余是 pi 默认的摘要。拿不到模型认证时退回 pi 自己的压缩。（**计划**，第三步：不再把 brief 放进上下文、压缩用 pi 默认摘要，状态栏保留；Commander 需要时自己跑 `crew brief`。）系统提示里有 teamup 铁律段（「压缩后先重读本手册」和 8 条铁律，约 650 字，抬头注明手册版本）；它在系统提示里，压缩后仍在。pi 按 section 比对，只在第一次运行补一次，之后不再计费。`teamup.md` 读不到时给一次 warning、不注入；关闭 Commander 时移除。
- 任务和报告路径来自 Commander 给实例打的 hc label（`crew.task`、`crew.report`、`crew.branch`），没打就显示 `(none)`。
- 列哪些实例：扩展调 `crew brief --json` 时不加 `--all`，所以只列**本会话终端派出去的**实例（hc 终端的 `parent`）。`pi.exec` 不另设环境，`HC_TERMINAL_ID` 从 pi 进程继承——`crew run` 上岗的和在 hc 终端里手开的 `pi --commander` 都有。轮换会话之后，旧会话派出的实例 `parent` 已结束，`crew brief` 会把它们以 `orphan: true`（人读行尾 `[orphan]`）列出来，扩展照常把它们算进 `N on duty`，新会话因此能接手；需要看别人的实例时手工跑 `crew brief --all`。

<details><summary>依据</summary>

- `pi-extension/src/index.ts`、`pi-extension/src/commander.ts`；`src/brief.rs`。
- `src/agent/pi.rs` 的 `wants_commander`、`write_teamup_brief`、`teamup_brief`；`pi-extension/src/commander.ts` 的 `claimOnce`、`crewCommand`、`applyTeamupSection`；`skills/teamup/SKILL.md` 的 `crew:teamup-brief` 标记。
- 实测：pi 1.6.1，`pi -e` 临时加载、临时 `CREW_HOME`；同一扩展两份副本一起 `-e` 加载（无判断时 flag 冲突退出，有判断时只一个 `/commander`、一条 brief，`/reload` 后照常）；`crew run` 真实上岗。见核对报告。
</details>

## 局限性

- 你在 `~/.pi/agent/mcp.json` 里配了同名 `crew` 服务器时，pi 以文件里的为准（pi 文档 `docs/mcp.md`），crew 注册的会被盖掉；装了替换内置 MCP 的扩展（如 pi-mcp-adapter）或在设置里禁用 `builtin:mcp` 时，`crew_mem_*` 不可用（**未实测**）。
- `crew agents` 的 `runtime_changes=yes` 只说明 pi 有扩展机制；除了 Commander 的 teamup 铁律段，crew 没有用它在运行中改提示或工具，记忆只在启动时注入一次。
- `pi --commander "<消息>"`：pi 1.6.1 把紧跟在扩展 flag 后面、不以 `-` 开头的参数当成 flag 的值（`dist/cli/args.js`），消息会被吞掉。先写消息或用 `pi "<消息>" --commander`（只读了源码，**未实测**）。
- （计划，第三步）在 shell 里 `export CREW_STAFF=…` 后直接 `pi --commander`，扩展会当成经 `crew run` 上岗，只注入铁律段、没有档案；不会重复注入。
- （计划，第三步）预渲染的文件过期了扩展不提示：在编辑器里改了档案后，到下一次跑 `crew brief` 之前看不到任何提示，pi 里注入的是旧内容。
- （计划，第三步）直接 `pi --commander` 的终端没有 `crew.staff` label，Commander 经 CLI 的写操作在 `memory.log` 等日志里记成人，权限也按人。
- （计划，第三步）扩展按路径前缀匹配项目根，不做 git 识别：worktree 现在放在主仓库根的 `.crew/worktrees/<slug>`（DESIGN 第 4 条），落在主仓库的前缀里，能拿到带该项目的那份；旧的外置 worktree（`../<项目>-wt/x`）不在前缀里，拿到的是不带项目的那份（没有该项目的项目记忆）。Commander 在主仓库根启动即可。
- 会话文件目录固定为 `~/.pi/agent/sessions/`，设置了 `PI_CODING_AGENT_SESSION_DIR` 时 `crew revive` 和协作图都找不到会话。
- 协作图只认 `pi session v3`；pi 升级会话格式后可能显示「⚠ 格式已变化」，需要更新 crew。
- 原生 Windows：npm 装的 `pi.cmd` 不能用，需用 `CREW_PI` 指向原生 `.exe`；真实 pi 在原生 Windows 上上岗**未实测**。

<details><summary>依据</summary>

- `src/agent/session.rs` 的 `session_file`、`src/agent/binary.rs` 的 `windows_lookup`、`script_refused`；DESIGN「以后再说」。
</details>

## 注意事项

- 系统提示在 argv 里，`ps` / `/proc/<pid>/cmdline` 可见，别往档案、记忆里放秘密。
- 别把 `--model`、`--thinking`（用 `effort` 字段）、`--skill`、`--session-id`、`--append-system-prompt` 等写进 `profile.toml` 的 `args`，会被拒绝启动（完整列表见 [README](README.md#profileargs-里不能写的参数)）。
- 不要在 pi 的全局 MCP 配置里放只给某个员工用的服务器，放进 crew 的 `config.toml` 或员工的 `mcp.toml`。
- 不要手改 `<CREW_HOME>/cache/pi-extension/` 下的文件，每次上岗都会重写。
