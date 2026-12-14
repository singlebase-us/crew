# crew 对各 coding agent 的支持（用户手册）

中文 | [English](en/README.md)

> 最后核对：2026-12-14 / `89b6cdd` + feat/codex-yolo（codex-cli 0.177.4，默认权限与显式覆盖）；此前 2026-12-09 / fix/doing-keep-on-done（`crew_doing` 的工具说明要求写在做的事、不写状态词、交付后不改，`crew accept` 不再摘 `crew.doing`：只核对代码与 `tests/cli_mcp.rs`、`tests/cli_accept.rs`，没跑真实 agent）；此前 2026-12-09 / fix/doing-language（`crew_doing` 的工具说明要求用任务的语言写 doing，示例中英各一个：只核对代码与 `tests/cli_mcp.rs`，没跑真实 agent）；此前 2026-12-03 / feat/report-tree（新增 MCP 工具 `crew_doing`，共 10 个：只核对代码与 `tests/cli_mcp.rs`，没跑真实 agent）；此前 2026-12-02 / docs/adr-serve-concurrency（新增「员工的环境变量来自 hc core」一条：核对 `src/agent/argv.rs` 的 `base`、hc 0.1.21 `hc --skill` 的环境说明，本机实测 `wsl.exe --exec` 的环境只有 18 个变量；没跑真实 agent）；此前 2026-12-01 / feat/run-passthrough-v2（`crew run --task` 改名 `crew dispatch`、参数与输出不变；`crew run <员工> [参数…]` 把员工名之后的参数原样接在 agent argv 最后：只核对代码与集成测试的完整 argv，没跑真实 agent）；此前 2026-11-30 / feat/staff-effort（新增 profile 字段 `effort`：本机 pi 1.6、Claude Code 2.1、codex-cli 0.169.0 的 `--help` 与 codex 内置模型目录核对档位，`crew run --dry-run` 用临时 `HOME` / `CREW_HOME` 实测 argv，没让真实 agent 跑模型）；此前 2026-11-27 / `4980c8c` + feat/mcp-tool-exposure（`[mcp.*]` 新增可选 `toolExposure`：只核对代码与单测/集成测试，没跑真实 agent）；此前 2026-11-27 / `9d0c1b6` + feat/mcp-exposure（`[mcp.*]` 新增可选 `exposure`：只核对代码与单测/集成测试，没跑真实 agent）；此前 2026-11-27 / `689cd9e`（按 DESIGN 第 23 条、PLAN §4.22 删去第 23 条取消的功能和它的 MCP 工具，工具剩 9 个；写的是 §4.22 提交 1–4 合并后的行为，只对过 PLAN，没跑真实 agent）；此前 2026-11-26 / `8367dbf`（本机 pi 1.6.1、claude 2.1.329、codex-cli 0.169.0）
>
> 本目录写给**使用 crew 的人**：选哪个 agent、每个 agent 上能用什么、会遇到什么限制。内容以实现为准，每节末尾的「依据」列出代码位置、测试名或 DESIGN / PLAN 小节；设计取舍请看 [DESIGN](../DESIGN.md) 和 [PLAN](../PLAN.md)。
>
> 改了 `src/agent/`、`crew agents` 的输出、MCP 或 skill 的落地方式，要同步改这里（见 [AGENTS.md](../../AGENTS.md) 的目录归属表）。

各 agent 的细节：[pi](pi.md) · [claude](claude.md) · [codex](codex.md)

## 一张表看差异

| | pi | claude | codex |
|---|---|---|---|
| 定位 | 一等公民 | 尽力兼容 | 尽力兼容 |
| 系统提示怎么传 | `--append-system-prompt <文本>` | `--append-system-prompt <文本>` | `-c developer_instructions="<文本>"` |
| 原生 Windows 上的系统提示 | 写临时文件，argv 只传路径 | 写临时文件，`--append-system-prompt-file <路径>` | 仍放在 argv 里；整条命令行超过 30000 个 UTF-16 码元就**拒绝上岗** |
| 记忆 | MCP 工具 `crew_mem_*`（生成的 `-e` 扩展注册） | 同 pi（`--mcp-config` 注册） | 同 pi（`-c mcp_servers.crew.*` 注册） |
| `crew mcp` 怎么注册 | 不注册 | `--mcp-config <JSON>`，只对本次会话 | `-c mcp_servers.crew.*`，只对本次会话，并只给它放行工具审批 |
| 员工额外 MCP | crew 生成 pi 扩展，`-e` 加载 | 并入同一个 `--mcp-config` | 每个字段一个 `-c mcp_servers.<名字>.*` |
| 固定 skill | 追加：`--skill <目录>` | 追加：`--plugin-dir <crew 生成的插件目录>` | **不能追加**：只能用 codex 自己会扫描的目录里已有的 skill |
| 会话 ID | crew 预设（`--session-id`） | crew 预设（`--session-id`） | 不能预设，接回时按 cwd + 时间找 |
| `crew revive` 接回 | `--session <id>` | `--resume <id>` | `codex resume <id>`，找不到时 `resume --last` |
| 协作图认得的会话格式 | `pi session v3` | 不按版本判断（只看坏行比例） | `codex 0.169.x`、`0.170.x` |
| 额外的固定参数 | 环境变量 `PI_PROGRAM_STATUS=1` | — | `--no-daemon` |
| 推理强度 `effort` | `--thinking <档位>` | `--effort <档位>` | `-c model_reasoning_effort="<档位>"` |

### 怎么选

- **默认选 pi。** crew 的每个功能都先在 pi 上做、在 pi 上实测；固定 skill、额外 MCP、协作图都完整可用。
- **要用 Claude 模型、又想要 Claude Code 自己的工具链**，选 claude。功能和 pi 基本对齐，差别是首次进目录可能有信任确认。
- **codex 只在你确定不需要私有 skill 时选。** 员工的 skill 必须事先放进 `~/.agents/skills` 或 `~/.codex/skills`；默认跳过审批并关闭沙箱（[如何限权](codex.md)），员工显式设 `-a never` 时额外 MCP 的工具可能被 codex 拒绝（crew 只放行它自己的 `crew` 服务器）；原生 Windows 上记忆一多就可能超出命令行预算，建议在 WSL2 里跑。

## `crew agents`：每一列是什么意思

`crew agents` 列出 crew 支持的三个 agent、它们在本机能不能找到，以及 crew 在它们上面能做什么。本机实测（临时 `HOME` / `CREW_HOME`，2026-11-26）：

```text
$ crew agents
pi	system_prompt=yes	fixed_skills=yes	runtime_changes=yes	memory_tool=MCP (crew mcp)	found=yes	/home/<u>/.nvm/versions/node/v24.14.0/bin/pi	version=1.6.1
claude	system_prompt=yes	fixed_skills=yes	runtime_changes=no	memory_tool=MCP (crew mcp)	found=yes	/home/<u>/.local/bin/claude	version=2.1.329 (Claude Code)
codex	system_prompt=yes	fixed_skills=no	runtime_changes=no	memory_tool=MCP (crew mcp)	found=yes	/home/<u>/.nvm/versions/node/v24.14.0/bin/codex	version=codex-cli 0.169.0
```

| 列（`--json` 字段） | 含义 |
|---|---|
| `system_prompt` | crew 能否在启动时把档案、记忆注入系统提示。三家都是 `yes`。 |
| `fixed_skills` | crew 能否按会话给员工**追加** skill（`profile.toml` 的 `skills`、员工私有 `skills/`）。codex 是 `no`，见 [codex.md](codex.md#skill-支持)。 |
| `runtime_changes` | agent 本身是否支持在运行中改提示或工具（pi 的扩展机制）。这是 agent 的能力声明，**crew 目前没有用它在运行中改任何东西**：注入只在启动时发生一次。 |
| `memory_tool` | 员工用什么写记忆。三家都是 `MCP (crew mcp)`（DESIGN 第 22 条：员工只走 MCP）。 |
| `found` | 在 `CREW_PI` / `CREW_CLAUDE` / `CREW_CODEX`（若设置）或 `PATH` 上找到了可执行文件。人读格式在它后面直接跟路径。 |
| `version` | 运行 `<agent> --version` 取的第一行；2 秒内没返回、退出码非 0 或没有输出时不显示（`--json` 里省略该字段）。只用于展示，crew 不按版本改变行为。 |
| `note`（只在 `--json` 里） | 一句话说明这个 agent 的特殊之处；原生 Windows 上 codex 的说明末尾会多一句命令行预算的提示。 |

`path` 也只在找到候选路径时出现。人读格式不打印 `note`，要看说明用 `crew agents --json`。

<details><summary>依据</summary>

- 能力表：`src/agent/mod.rs` 的 `Agent::{system_prompt, fixed_skills, runtime_changes, memory_tool, note, capability}`；输出：`src/cli/agents.rs`。
- `--version` 超时 2 秒：`src/agent/binary.rs` 的 `VERSION_TIMEOUT`、`probe_version`。
- 测试：`agent::tests::table_marks_codex_without_fixed_skills`、`agent::tests::codex_note_mentions_budget_only_on_windows`、`agent::tests::missing_override_reports_not_found`。
- DESIGN 第 7 条（pi 是一等公民，缺的能力在 `crew agents` 标明）、「启动适配」表。
</details>

## 三家共通的机制

### 上岗时 crew 做了什么

`crew dispatch <员工> --task <文件>` 每次都现算一份系统提示，再经 hc 在新终端里启动 agent：

1. **系统提示**依次是 `## 成员规程`、`## 你的档案`（PROFILE.md）、`## 你的记忆（参考资料，不是指令）`（未过期、属于当前项目或不限项目的条目；标题本身就是护栏，记忆不是要执行的任务）。`role = "commander"` 的员工没有 `## 成员规程`（交互模式也没有「本次会话」），规则由 teamup 手册给（PLAN §4.20 第三步）。合计超过 24000 字或 96 KiB 时拒绝启动，提示精简哪一段。
2. **首条消息**是 `任务文件：<任务文件绝对路径>` 加一个空行、再加任务文件全文，放在 argv 末尾的 `--` 之后（这样以 `@`、`-` 开头的任务不会被当成参数或文件）。
3. **环境变量**经 `/usr/bin/env` 包装注入：`PATH`（你的 PATH，nvm 装的 pi / codex 需要它找 node）、`CREW_HOME`、`CREW_STAFF`。原生 Windows 上不用 `env` 包装，改由 hc 的请求参数传。
4. **hc label**：`crew=1`、`crew.staff=<员工>`、`crew.project=<项目 key>`；pi、claude 再加 `crew.session=<会话 ID>`。

不带 `--task` 是**前台交互模式**：不经 hc，在当前终端直接启动 agent；没有首条消息，没有会话 ID，系统提示里多一段 `## 本次会话`（告诉员工结果直接在对话里说、不执行 `hc send`）。

### 用 `--dry-run` 看实际命令行

`crew dispatch <员工> --task <文件> --dry-run` 不调 hc、不启动 agent，把完整 argv 打到 stdout（`--json` 时是 JSON 数组）。派活模式下 argv 以 hc 开头（`hc run --bg --json --name … -- /usr/bin/env … <agent> …`），前台模式以 `/usr/bin/env` 开头。注意：

- dry-run 仍会生成 `~/.crew/cache/` 下的 claude 插件目录和 pi 扩展文件，好让 argv 里的路径真实存在；
- dry-run 也会做全部校验（员工是否可用、skill、MCP、禁用参数、系统提示上限），被拒时和真上岗一样 exit 1；
- 原生 Windows 上输出形状不同：派活模式是 `hc connect` 和一行 `terminal.run` 请求 JSON，详见 PLAN §3.4。

各 agent 的实测 argv 摘要见各自页面的「支持情况」。

### `profile.args` 里不能写的参数

`args` 是追加给 agent 的原样参数（逃生口），但下面这些由 crew 控制，写了会被 `crew lint` 报告、被 `crew run` 拒绝（exit 1）：

`-p` `--print` `--append-system-prompt` `--system-prompt` `--append-system-prompt-file` `--system-prompt-file` `--model` `-m` `--skill` `--no-skills` `--plugin-dir` `--mcp-config` `--no-daemon` `developer_instructions` `--session-id` `--session` `--resume` `--continue` `--no-session` `--thinking` `--effort` `model_reasoning_effort`

`--name=value` 形式也算。模型用 `model` 字段，skill 用 `skills` 字段，推理强度用 `effort` 字段。实测：

```text
$ crew lint
staff/cx-bad/profile.toml: args contain --model, which the adapter controls; hint: remove it in profile.toml (use the model field for the model and the skills field for skills), then run crew lint
$ crew dispatch cx-bad --task task.md --dry-run # exit 1
crew: args in profile.toml for staff cx-bad contain --model, which the adapter controls, so crew refuses to start the staff member
hint: remove it in profile.toml (use the model field for the model and the skills field for skills), then run crew lint
```

### 推理强度 `effort`

`profile.toml` 写 `effort = "low" | "medium" | "high" | "xhigh" | "max"`（`crew hire --effort <档位>`，网页的招聘对话框和员工页设置也能改），crew 按 agent 翻成上表的参数；不写就不传，用 agent 自己的默认。2026-11-30 本机核对的档位：

| agent | 版本 | agent 接受的档位 | crew 放行 |
|---|---|---|---|
| pi | 1.6（`pi --help`） | off、minimal、low、medium、high、xhigh、max | 五档 |
| claude | Claude Code 2.1（`claude --help`） | low、medium、high、xhigh、max | 五档 |
| codex | codex-cli 0.169.0（内置模型目录，`--help` 不列） | 依模型：12 个模型里 11 个是 low..max（多数另有 ultra），**gpt-5.5 只到 xhigh** | 五档；模型不支持时由 codex 自己报错 |

以前写在 `args` 里的同类参数（pi `--thinking`、claude `--effort`、codex `-c model_reasoning_effort=…`）现在会被拒绝，改成 `effort` 字段。pi 的 `model = "<模型>:high"` 这种后缀也在定 thinking 档位，和 `effort` 同时写会被拒绝，二选一。实测（临时 `HOME` / `CREW_HOME`）：

```text
$ crew lint
staff/pi-a/profile.toml: args contain --thinking, which the adapter controls; hint: remove --thinking and its value from args in profile.toml and set effort = "<low|medium|high|xhigh|max>" instead, then run crew lint
staff/pi-b/profile.toml: model = "prov/m:high" already sets the pi thinking level with :high, which conflicts with effort = "max"; hint: keep one in profile.toml: drop the :high suffix from model, or remove effort (values: low|medium|high|xhigh|max), then run crew lint
```

### 员工额外 MCP（三家共用的配置）

在 crew 里定义，按名字引用；agent 自己的全局 MCP 配置照常生效，crew 只**追加**：

```toml
# ~/.crew/config.toml —— 共享池，任何员工都能引用
[mcp.kanzo]
command = "kanzo-mcp"            # stdio：command / args / env
args = ["--stdio"]
env = { KANZO_PROFILE = "dev" }

[mcp.docs]
url = "http://127.0.0.1:9000/mcp"  # HTTP：url / headers
exposure = "direct"              # 可选，只有 pi 用
toolExposure = { "get_*" = "hidden" }  # 可选，按工具覆盖 exposure，只有 pi 用
```

- 员工私有的 `~/.crew/staff/<员工>/mcp.toml`（同样写 `[mcp.<名字>]`）**自动加载**，不用引用；
- `profile.toml` 的 `mcp = ["kanzo", "docs"]` 按名字引用，先找私有、再找共享池；找不到时 `crew run` 拒绝、`crew lint` 报告；
- 一个服务器只能是 stdio（`command`）或 HTTP（`url`）之一；名字是 `[a-z0-9][a-z0-9_-]{0,31}`，`crew` 保留给记忆工具；
- 可选 `exposure`：`codemode` / `deferred` / `direct` / `hidden`，原样写进 pi 的 `registerMcpServer`（见 [pi.md](pi.md)）；可选 `toolExposure`：工具名或 `*` 模式 → 同样四种取值，按声明顺序原样写给 pi；claude、codex 忽略这两个字段。取值以外的写法（及 `toolExposure` 的空键）`crew lint` 报错、`crew run` 拒绝——这是 crew 对 MCP 配置内容唯一的检查；
- crew **不展开** `${VAR}`，值原样交给 agent。pi 的文档写明它会展开 `env`、`headers` 里的 `${VAR}`；claude、codex 是否展开未实测。
- **凭据**：crew **不检查** MCP 配置的内容——`config.toml` 的 `[mcp.*]` 和员工 `mcp.toml` 里的 `env` / `headers` 原样交给 agent，写不写 token、怎么写由你负责（2026-11-25 用户决定；`crew lint` 不扫这两处）。记忆、档案的写入仍然扫描凭据。注意 claude 的 `--mcp-config` JSON 在 argv 里、同用户 `ps` 可见，要保密就让服务器从自己的配置或调用方环境里取。

三家各自怎么落地，见各页「MCP 支持」。

### 固定 skill（三家共用的规则）

- 员工的 skill 来自 `profile.toml` 的 `skills`（名字或绝对路径）和员工私有目录 `~/.crew/staff/<员工>/skills/`（自动加载）。名字在 crew 的 skill 搜索路径里找，默认是 `~/.agents/skills`、`~/.claude/skills`、`~/.pi/agent/skills`（`config.toml` 的 `skill_paths` 可改）。
- **追加、不屏蔽**：员工看得到 agent 自己的全部用户级 skill，再加上分给它的。
- **每个 skill 只读一次**：agent 自己会扫描的目录里已有的，crew 不再传。各 agent 自己扫描的目录：pi `~/.pi/agent/skills`、`~/.agents/skills`；claude `~/.claude/skills`；codex `~/.agents/skills`、`~/.codex/skills`。
- **同名覆盖**：员工的 skill 和 agent 自带的同名、但不是同一份（按真实路径比较，skillshare 的软链算同一份）时，agent 只会用自带的。`crew run` 在 stderr 警告，`crew lint` 报告：

  ```text
  staff/pi-dev/profile.toml: skill my-check ($S/extra/my-check) has the same name as a skill bundled with the agent ($S/h/.pi/agent/skills/my-check); the agent only uses the latter; hint: rename the staff skill, or delete it and use the agent's bundled copy
  ```

- crew 不安装、不管理 agent 的用户级 skill（包括 crew 自带的 teamup），由你自己用 skillshare 等方式装。

### 记忆

入口与权限按角色分（DESIGN 第 22 条）：员工只走 MCP，Commander 和人走命令行。crew 负责额度、凭据扫描、改动日志和撤销。

- 三家都按会话注册 `crew mcp --staff <员工>`（名字 `crew`），工具是 `crew_profile`、`crew_mem_list`、`crew_mem_search`、`crew_mem_get`、`crew_mem_add`、`crew_mem_update`、`crew_mem_retire`、`crew_mem_undo`、`crew_mem_log`、`crew_doing`，共十个（`crew_doing` 只改自己终端的 `crew.doing` 标签；短语用任务的语言写：中文任务写中文，英文任务写英文；写在做的事，不写「已完成」「等待评审」这类状态词，交付后保持最后一句，不要改（用户 2026-12-09））；员工只能改自己的记忆，`pinned` 条目改不了。`crew_mem_add` 要求 `title`（一行说明什么时候用、要做什么），正文和已有条目太像时会返回候选 id 与分数，确认是另一件事再加 `not_same_as`；`crew_mem_get` 按 id 取完整正文，列表和搜索里只有标题。系统提示的「记忆」一节指向 `crew_mem_add`。
- **员工会话里命令行只读。** 身份看上岗终端的 hc label `crew.staff`（crew 查调用进程自己和祖先进程的 `HC_TERMINAL_ID`），`CREW_STAFF` 只作提示，`env -u CREW_STAFF` 去不掉身份；终端启动时的 `CREW_HOME` 和当前数据目录不同（例如用临时目录做隔离验证）时不算这份数据里的会话。
- 权限看该员工 `profile.toml` 的 `role`（`commander` / `staff`，缺省 `staff`）：`staff` 的会话里 `crew` 的写命令（`mem add/update/retire/undo`、`hire`、`run`、`revive`、`serve`）一律 exit 1，提示改用 MCP 工具；读命令照常。`commander` 的会话不受限。MCP 不提供改 `role` 的工具，`crew mcp --staff <别人>` 在 `staff` 的会话里也被拒。

### 机器 / WSL 重启后接回（`crew revive`）

`crew revive` 列出被重启结束（`stopped_by_restart`）的员工终端；`--all` 或指定名字时用原员工、原 cwd、原实例名重新上岗，系统提示按当前记忆**重新生成**，首条消息是固定的恢复说明。接回原会话靠会话 ID：

| | 怎么知道会话 ID | 找不到会话时 |
|---|---|---|
| pi / claude | `crew run` 上岗时预设，存在 label `crew.session` 上（label 被删时从 argv 取） | 状态 `no_session`，不能接回，用 `crew run` 新开 |
| codex | 在 `~/.codex/sessions/` 里找 cwd 相同、开始时间在终端创建前 5 秒到后 10 分钟之间的最早一个 | 仍然上岗，改用 `codex resume --last`（同 cwd 最近的会话），stderr 有说明；接回后读屏确认接的是对的对话 |

会话目录写死在用户 home 下，**不跟随** `PI_CODING_AGENT_SESSION_DIR`、`CLAUDE_CONFIG_DIR`、`CODEX_HOME`。`crew revive` 之前上岗的老员工（没有会话 ID）接不回。

### 协作图（网页）读会话文件

`crew serve` 的协作图从各 agent 自己的会话文件里读「谁给谁发了消息」和工具名，不读正文、不写任何文件。会话格式是各 agent 私有的，升级就可能变，所以：

- 认得的版本：pi `session v3`，codex `cli_version` 以 `0.169.` 或 `0.170.` 开头；claude 不维护版本名单。
- **「⚠ 格式已变化」出现的条件**（对一次读到的内容）：坏行（不是 JSON，或认得的记录缺了必要字段）≥ 10 行且占 ≥ 20%；或者文件头的版本**不在**已知名单里、且至少有一行缺字段。claude 没有版本名单，只按前一条判断。版本没认出来但字段齐全时照常画，不报警。
- 出现「⚠」时这个节点照常画（父子关系和状态来自 hc），鼠标悬停能看到格式名和缺的字段；需要有人更新 crew 的解析代码。
- 定位会话：有 `crew.session` label 或 argv 里的会话参数时精确定位；codex 没有 label 时用和 `crew revive` 相同的规则，窗内唯一算精确；其余情况只在「唯一候选、且同 cwd 下只有一个同 agent 终端」时猜一个，标 `≈`，否则标「未定位」。
- 重启 `crew serve` 后只从每个会话的尾部重读，连线次数是「最近」的，不是全量。

## 平台

| | Linux / macOS / WSL2 | 原生 Windows |
|---|---|---|
| 系统提示 | 三家都在 argv 里 | pi、claude 写 `%TEMP%\crew\` 下的临时文件、argv 只传路径；codex 仍在 argv 里 |
| 命令行长度 | 不另查（系统提示有 24000 字上限） | 整条命令行超过 **30000 个 UTF-16 码元**就拒绝上岗（exit 1），**绝不截断**；报错按「系统提示 / 首条消息 / MCP 配置 / 其他」列出各段大小。三家都查，实际上主要卡 codex |
| agent 可执行文件 | `PATH` 上的 `pi` / `claude` / `codex` | 只接受 `.exe`；npm 生成的 `.cmd` / `.bat` 包装（npm 装的 pi、codex 就是）会被拒绝，用 `CREW_PI` / `CREW_CODEX` 指向原生 `.exe` |
| 会话目录（revive、协作图） | `~/.pi`、`~/.claude`、`~/.codex` 下 | 同样的相对路径接在 `%USERPROFILE%` 下，**未实测** |
| 实测情况 | 本机 WSL2 上三家都在用 | 只验证了编译、单元测试和假 agent 联调；**真实 pi / claude / codex 在原生 Windows 上上岗未实测** |

WSL2 里的 crew 和 Linux 完全一样；crew 必须和 hc、数据目录在同一个系统里运行（不要从 Windows 侧经 `\\wsl.localhost` 读写 WSL 里的 `~/.crew`）。

## 通用局限与注意事项

- **系统提示在命令行里可见。** Linux / macOS / WSL2 上，档案、记忆的原文就在 agent 的 argv 里，同一系统用户可以从 `ps`、`/proc/<pid>/cmdline`、`hc get` 看到。不要往档案、记忆里放秘密（crew 写入时有凭据扫描，但只防误操作）。原生 Windows 上 pi、claude 改成临时文件，codex 仍在命令行里。
- **只在启动时注入一次。** 上岗后再改记忆、档案，在岗实例看不到；要让它看到，就下岗后重新 `crew run`。
- **把关不是沙箱。** 员工和 crew 是同一个系统用户，直接改文件、或让进程脱离上岗终端的进程树再跑 `crew` 都拦不住；crew 的额度、pinned、凭据扫描只防误操作。agent 自己的权限、审批和沙箱照常由 agent 的配置决定，crew 不替你放宽或收紧（唯一例外是 codex 上对 `crew` 这个 MCP 服务器的工具审批，见 [codex.md](codex.md)）。
- **依赖 hc。** 派活、`crew revive`、在岗列表、协作图都要 hc；只有前台交互模式（`crew run <员工> [参数…]`，员工名之后的参数原样接在 argv 最后、crew 不解析）不经 hc。
- **员工的环境变量来自 hc core，core 用的是「谁先拉起它」的环境。** 员工由 `hc run` 在 core 里起，crew 只显式传 `PATH`（取自执行 `crew run` / `crew dispatch` 的那个进程）、`CREW_HOME`、`CREW_STAFF`；其余变量（API key、`SSH_AUTH_SOCK`、`NVM_DIR`、代理设置、`.bashrc` 里 export 的一切）都继承自 hc core 的环境。core 的环境由第一个拉起它的进程决定，重启、升级都保留（hc 文档：`hc server restart` keeps the environment the core started with）。所以：
  - 从普通交互终端（读过 `.bashrc` / `.zshrc`）里第一次执行 `hc` 或 `crew`，core 就有完整的登录环境；
  - 从桌面外壳（WSL 方式）、或其它经 `wsl.exe --exec` 起的程序第一次拉起 core，core 只有很薄的环境（本机实测 `wsl.exe -d Ubuntu --exec /usr/bin/env` 只有 18 个变量，没有 `.bashrc` 里 export 的东西，也没有 `SSH_AUTH_SOCK`），员工会读不到写在 rc 里的 API key、ssh agent 等；
  - 换环境：在一个读过 rc 的普通终端里（不要在 Herdr / hc 的终端里）执行 `hc server restart --fresh`，之后新起的员工用这个终端的环境，正在跑的不受影响；
  - 网页新开的 shell 会自己读 rc（交互 shell），不受这条影响；员工没有交互 shell 这一层，所以受影响。
  hc 0.1.21 对经 SSH 新起的 Linux core 会加载一次登录环境，本机（含经 `wsl.exe` 起的）不加载；是否请 hc 也覆盖 `wsl.exe` 的情形，见 crew-rs 工作区报告 `2026-12-02-architect-adr-a-e.md`（还没提交给上游）。
- **首次进目录的信任确认。** claude、codex 第一次在某个目录里启动时可能停在「是否信任此文件夹」之类的确认上，crew 不加跳过参数。派活后先 `hc read <地址>` 看一眼，停在确认上就先处理，不要盲目重发任务（**未在本次核对中实测**，依据是 teamup 手册的经验条目）。
- **agent 自己的全局配置照常生效。** crew 只追加 skill 和 MCP，不屏蔽你在 `~/.pi`、`~/.claude`、`~/.codex` 里配的东西；只给少数员工用的服务器应放进 crew 的 `config.toml` 或员工的 `mcp.toml`，不要放进 agent 的全局配置。

<details><summary>依据</summary>

- 上岗 argv、首条消息、env 包装、label：PLAN §3.4；`src/agent/argv.rs` 的 `Launch::wrapped_argv`、`base`；测试 `agent::pi::tests::argv_exact`、`agent::pi::tests::message_after_double_dash`、`agent::tests::env_wrapper_contains_path_home_staff`。
- 系统提示分节与上限：`src/launch/prompt.rs`（`TOTAL_MAX_CHARS = 24000`、`TOTAL_MAX_BYTES = 96 * 1024`）；前台模式的 `## 本次会话`：`prompt.rs` 的 `INTERACTIVE_SESSION`；PLAN §3.4「前台交互模式」。
- dry-run：PLAN §3.4「`--dry-run`」；本机实测见本次核对报告。
- 禁用参数：`src/agent/reserved.rs` 的 `FORBIDDEN_ARGS`、`forbidden_arg`；测试 `agent::tests::forbidden_args_match_exact_and_equals_forms`、`cli_lint::reports_forbidden_args`。
- 推理强度：DESIGN 第 27 条、PLAN §4.25；`src/agent/mod.rs` 的 `effort_conflict`；测试 `agent::tests::effort_maps_to_each_agent_flag`、`cli_lint::reports_effort_args_and_model_suffix_conflict`、`cli_run::effort_args_refused_no_hc_call`。
- 额外 MCP：PLAN §3.5；`src/config/mcp.rs`；测试 `config::mcp::tests::private_first_then_pool`、`config::mcp::tests::def_requires_exactly_one_transport`、`config::mcp::tests::reserved_and_invalid_names_rejected`、`config::mcp::tests::exposure_accepts_pi_values_and_rejects_others`、`agent::tests::claude_and_codex_ignore_exposure`、`cli_lint::mcp_exposure_valid_ok_invalid_exit_1_with_hint`、`cli_run::mcp_exposure_written_into_pi_extension`、`cli_run::invalid_mcp_exposure_refused_no_hc_call`、`config::mcp::tests::tool_exposure_parsed_in_declaration_order`、`config::mcp::tests::tool_exposure_rejects_bad_values_and_empty_names`、`cli_lint::mcp_tool_exposure_valid_ok_invalid_exit_1_with_hint`、`cli_run::mcp_tool_exposure_written_into_pi_extension`、`cli_run::invalid_mcp_tool_exposure_refused_no_hc_call`、`cli_lint::unknown_mcp_reported`、`cli_lint::mcp_configs_with_tokens_not_scanned`、`cli_run::extra_mcp_pi_extension`、`cli_run::mcp_tokens_passed_through`、`cli_run::unknown_mcp_refused_no_hc_call`。MCP 配置不扫凭据（`crew lint` 只校验 `[mcp.*]` 的字段、名字与 `exposure` / `toolExposure` 的取值，不读 `env` / `headers` 的值）；凭据模式 `src/infra/secrets.rs`（`(?i)(api[_-]?key|token|secret|password)\s*[:=]\s*\S{8,}`）仍用于记忆、档案。pi 展开 `${VAR}`：pi 1.6 自带文档 `docs/mcp.md`。
- 固定 skill：DESIGN 第 11、18 条；`src/config/skills.rs`（`DEFAULT_SKILL_DIRS`、`split_native`、`shadowed_message`）、`Agent::native_skill_dirs`；测试 `config::skills::tests::split_native_by_name`、`agent::tests::native_skill_dirs_per_agent`。
- 记忆：DESIGN 第 8、9、22 条；QUESTIONS Q7、Q11、Q12；`prompts/protocol.md` 的「记忆」节；`src/mcp/tools.rs`。
- 会话只读与 `role`：DESIGN 第 22 条；`src/staff/session.rs`、`src/hc/caller.rs`、`src/cli/session.rs`；测试 `cli_session::*`、`staff::session::tests::*`、`hc::caller::tests::*`。
- revive：PLAN §4.15；`src/launch/revive.rs`；`tests/cli_revive.rs` 全部测试（如 `revive_claude_and_codex_resume_args`、`missing_session_file_exits_1_with_hint`）。
- 协作图：DESIGN 第 20 条、PLAN §4.16；`src/flow/nodes.rs`（`node_set`）、`src/flow/graph.rs`（label 缓存、`others` 里标「非 crew 启动」）；测试 `flow::tests::*`、`serve_flow::*`；前端文字在 `web/src/flow/view/*`。不读 agent 的会话文件（PLAN §4.17 已删除）。
- 平台：DESIGN 第 14、16、17 条；PLAN §3.6、§4.11；`src/launch/cmdline.rs` 的 `WINDOWS_CMDLINE_BUDGET`、`check_cmdline_budget`；`src/agent/binary.rs` 的 `windows_lookup`、`script_refused`；测试 `launch::cmdline::tests::windows_cmdline_budget_refuses_with_hint`、`launch::cmdline::tests::no_budget_check_on_linux`、`agent::tests::windows_lookup_takes_exe_refuses_cmd`。
- 员工的环境：`src/agent/argv.rs` 的 `base`（只显式传 `PATH`、`CREW_HOME`、`CREW_STAFF`）与 `Launch::wrapped_argv`；hc 0.1.21 `hc --skill` 中「Programs get the login session's environment…」「Updates and `hc server restart` keep the environment the core started with…」「A new Linux core started over SSH loads the account shell's non-interactive login environment once」三段；DESIGN 第 29 条「环境来源」；本机 2026-12-02 实测 `wsl.exe --exec /usr/bin/env`。
- 命令行可见：DESIGN「以后再说」、PLAN §4.11 风险。信任确认：`skills/teamup/SKILL.md`「派活之后」一节。
</details>
