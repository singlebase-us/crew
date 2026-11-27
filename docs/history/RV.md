> PLAN §4.15 在 2026-11-27 瘦身前的原文（基于 `bbd4ddd`），原样保留作历史记录：不再维护，里面的路径、测试名、行号可能已经过时。现行契约见 `docs/PLAN.md` §4.15。

### 4.15 RV：`crew revive`（机器 / WSL 重启后接回原会话）

用户 2026-11-24 的需求：Windows 或 WSL 重启会结束 hc core 下的全部进程（`hc server restart` 不会），终端变成 `reason: stopped_by_restart`；agent 的对话记录还在磁盘上，但员工要 Commander 手工重开、手写恢复说明。`crew revive` 把这些员工用原员工、原 cwd、原实例名重新上岗，并接回原来的会话。

#### 实测（hc 0.1.21，2026-11-24）

- 已结束终端的 `hc get <t> --json` 保留 `argv`、`cwd`、`name`、`created_ms`、`labels`（含 `crew.staff`、`crew.project` 和自定义 label）；`hc ls --all --json` 只有 `reason`，没有 `labels`、`argv`。
- 已结束终端可以 `hc label <t> k=v`（打上后 `hc get` 能读到）。
- 已结束终端不占名字：同名的新终端可以 `hc run --name`。
- `stopped_by_restart` 可以在私有 `HC_SESSION` + 临时 XDG 下复现：`kill -9` 该 session 的 holder 和 core（以及子进程），下一条 hc 命令自动拉起 core 后，原来的 live 终端都变成 `stopped_by_restart`。`hc kill` 得到的是 `killed`，不能用来模拟。

#### 会话 ID 存在哪

存在 hc 的 label `crew.session=<id>` 上（`crew run` 打，§3.4）。不写 `~/.crew`、不写项目仓库（DESIGN 第 4、10 条）；终端被 `hc rm` 之后就无从恢复，这正是想要的语义。Linux / macOS 上 argv 里也有 `--session-id <id>`，label 缺失时（例如被人手工删了）从 argv 取（只在 `src/agent/` 里认参数名）。

| | 上岗（`crew run` 派活） | 会话文件（revive 检查是否存在） | 恢复 |
|---|---|---|---|
| pi | `--session-id <uuid>` | `~/.pi/agent/sessions/*/<时间>_<id>.jsonl` | `--session <id>` |
| claude | `--session-id <uuid>` | `~/.claude/projects/*/<id>.jsonl` | `--resume <id>` |
| codex | 不能预设，不加参数、不打 label | 在 revive 时找：`~/.codex/sessions/YYYY/MM/DD/rollout-*.jsonl` 首行 `session_meta` 的 `cwd` 等于原 cwd、`timestamp` 落在 `[created_ms − 5 s, created_ms + 10 min]` 里的最早一个 | 子命令 `resume <id>`；找不到时退到 `resume --last`（codex 默认只在同 cwd 里找），输出里注明 |

- UUID v4 由 crew 自己生成（随机源同 `crew serve` 的 token：unix 读 `/dev/urandom`，Windows 用 `BCryptGenRandom`，从 `serve::token` 挪到新模块 `src/random.rs`），不引入 uuid crate。
- `crew run` 的 `--json` 加 `session` 字段（codex 为 `null`）；前台交互模式不加会话参数（不经 hc，revive 管不到）。
- `profile.args` 里再禁止 `--session-id`、`--session`、`--resume`、`--continue`、`--no-session`（和适配层的会话参数冲突），lint 一并报告。
- 已知限制：不跟随 `PI_CODING_AGENT_SESSION_DIR`、`CLAUDE_CONFIG_DIR`、`CODEX_HOME` 等目录覆盖变量（同 DESIGN 第 11 条的写死目录）；本功能之前上岗的 pi、claude 员工没有会话 ID，revive 报「找不到会话」，只能 `crew run` 新开。

#### 命令

```
crew revive [<实例名或地址>...] [--all] [--report-to ADDR] [--dry-run] [--json]
```

1. **发现**：`hc ls --json --all` 取 `reason == stopped_by_restart` 且不是远端地址（`is_remote_address`）的终端，逐个 `hc get <地址> --json`。员工名取 label `crew.staff`，没有时取 argv 里的 `CREW_STAFF=<名字>`（Linux / macOS 的 env 包装）；都没有的不是 crew 员工，忽略。带 label `crew.revived` 的已经恢复过，忽略。不属于当前 `CREW_HOME` 的（`TerminalInfo::belongs_to`，§4.20：env 包装里有 `CREW_HOME=` 时比它，没有时看员工是否在本 home）不列出、`--all` 不接回；先过滤再按实例名取最新，别的 home 的同名实例不会挡住本 home 的。同一实例名有多个候选时只取 `created_ms` 最大的那个，其余忽略（它们之后又上过岗）。
2. **判定**每个候选的状态：
   - `live`：hc 里已有同名在线终端，跳过（`crew: <实例> is already running (hc has a live terminal with this name), skipping` + `hint: look at it with hc read <实例>`）；
   - `no_session`：pi、claude 没有会话 ID 或会话文件不存在 → 不能恢复（`the session file <会话 ID> for <agent> does not exist, so it cannot be resumed` 或 `the old terminal has no session ID (it most likely started before crew revive existed), so it cannot be resumed` + `hint: start a new one with crew run <员工> --cwd <cwd> --name <实例>`）；
   - `project_changed`：旧终端有 `crew.project`，但按原 cwd 现在算出的 project key 和它不同（例如 worktree 删掉后 agent 的 shell 把它重建成空目录，「不在 git 仓库里就用目录本身」算出另一个 key）→ 不接回，否则系统提示、记忆注入、MCP 记忆写入都会对到错的项目（`its cwd <cwd> now belongs to project <新 key>, but the old terminal ran in project <旧 key> (...), so it is not resumed there` + `hint: start it in a directory of project <旧 key> with crew run <员工> --cwd <directory> --task <旧终端的 crew.task，没有时 <original task file>> --name <实例>`）。旧终端没有 `crew.project`、或 cwd 识别失败（目录不存在由 `run::plan` 拒绝）时不做这一判定。判定在 `live` 之后、找会话之前；
   - `ready`：可以恢复；codex 找不到会话文件时也是 `ready`，`session` 为 `null`、`resume` 为 `last`。
3. **不带 `--all`、也不带名字**：只列出，什么都不启动，按实例名排序。人读格式每行 `<旧地址>\t<实例名>\t<员工>\t<agent>\t<状态>\t<cwd>`；`--json` 见下。只列出时总是 exit 0，`no_session`、`project_changed` 的提示写 stderr（第 6 条的失败退出码只在真正上岗时适用）。
4. **`--all` 或指定名字**：对选中的 `ready` 候选逐个上岗；名字（实例名或旧地址）不在候选里时 exit 1 并提示 `crew revive` 查看可恢复的列表；点名的是别的 home 的旧终端时 exit 1，说明它属于哪个 home（argv 里有 `CREW_HOME=` 就写出来：`<名字> (<地址>) is a terminal of staff <员工> in crew home <那个 home>, not in <本 home>` + `hint: revive it from its own home: CREW_HOME=<那个 home> crew revive <名字>`；没有时说员工不在本 home，hint 写 `CREW_HOME=<that home> crew revive <名字>`）。上岗走 `crew run` 的同一套 `run::plan`：员工、cwd 取原终端的，实例名用原名（显式 `--name`），系统提示**重新生成**（当前档案、记忆、交接；回报地址取 `--report-to`，否则 `$HC_TERMINAL_ID`，都没有就拒绝），首条消息是固定的恢复说明：

   > 机器或 WSL 重启后恢复上岗（crew revive）：接着之前的任务做。先 git status 看进度，回报地址以系统提示里的为准。

   argv 在 §3.4 的基础上把会话参数换成恢复参数（上表），新终端照常打 `crew`、`crew.staff`、`crew.project` label，会话 ID 已知时再打 `crew.session=<id>`（codex 找到的 ID 也打，下次 revive 直接用）。之后（`Request.labels`，同在 `hc run` 的 `--label` 里，`--dry-run` 可见）带上旧终端其余 `crew.` 前缀、值为字符串的 label，按键排序：Commander 打的 `crew.task` / `crew.report` / `crew.branch`、`crew accept` 打的 `crew.verdict` / `crew.accepted_at`（§4.21）都在内；不带的是 crew run 自己重新打的 `crew`、`crew.staff`、`crew.project`、`crew.session`，以及 `crew.revived`、非 `crew.` 前缀的 label（`revive::carried_labels`）。
5. **防重复**：上岗成功后 `hc label <旧地址> crew.revived=<新地址>`。不 `hc rm` 旧终端：保留屏幕快照，出问题时还能看。打 label 失败只警告（新员工已经在岗；下次 revive 会因同名在线而跳过它）。
6. 一个候选失败（`no_session`、`project_changed`、plan 拒绝、hc 失败）不影响其他候选；最后有任何失败 exit 1（hc 失败时 exit 3）。`live` 跳过不算失败。`--dry-run`：照常发现和判定，打印每个候选的 `hc run` argv（同 `crew run --dry-run`），不启动、不打 label。

`--json`（列出与上岗共用一个结构，结构变化视为接口变更）：

```json
{"terminals": [{"address": "t10n", "instance": "scout-gui", "staff": "scout", "agent": "pi",
  "cwd": "/home/u/repo", "session": "<id 或 null>", "resume": "id|last|null",
  "status": "ready|live|no_session|project_changed|started|failed",
  "new_address": "t12 或 null", "error": "失败原因或 null"}]}
```

`--dry-run --json` 是 `{"terminals": [{…同上…, "argv": [...]}]}`。

#### 代码

- `src/random.rs`：`bytes::<N>()`、`uuid_v4()`；`serve::token` 改用它。
- `src/agent/`：`Session { Fresh(id) | Resume(id) | ResumeLast }` 进 `Ctx`；pi、claude、codex 各自拼参数；`agent::session_from_argv`、`AgentKind::presets_session`、`AgentKind::session_file`、`codex::find_session`。
- `src/hc.rs`：`get_terminal(addr)`（`hc get <addr> --json`）、`set_labels(addr, &[(k, v)])`（`hc label <addr> k=v…`）。
- `src/run.rs`：`Request.resume: Option<Session>`（有值时是派活模式，首条消息用固定的恢复说明）；`Request.labels`（排在 crew 自己的 label 之后，revive 带旧 label 用，`crew run` 为空）；派活时为 pi、claude 生成会话 ID；`Plan`、`Outcome` 加 `session`。
- `src/revive.rs`：发现、判定、逐个上岗、打 label；`src/cli/revive.rs` 只做参数和输出。
- 假 hc：`get <addr>` 输出 `$FAKE_HC_GET_DIR/<addr>.json`（没有时 exit 1）；`ls` 带 `--all` 时才输出 `$FAKE_HC_LS_ALL_REPLY`（和真实 hc 一致：不带 `--all` 只列在线终端）。

#### 验收测试

- 单元：`random::tests::uuid_v4_format`；`agent::pi::tests::session_args`、`agent::claude::tests::session_args`、`agent::codex::tests::resume_args`（完整 argv，含 `resume --last`）；`agent::tests::session_from_argv_reads_pi_and_claude`；`agent::tests::session_file_lookup`（pi、claude 按文件名找）；`agent::codex::tests::find_session_by_cwd_and_time`（cwd 不同、时间窗外的不算，取最早的）；`hc::tests::get_and_label_argv`；`revive::tests::newest_candidate_per_name`、`revive::tests::carried_labels_skip_run_labels_and_revived`。
- 集成（`tests/cli_revive.rs`）：
  - `run_presets_session_id`（`crew run` 的 pi / claude argv 头两个参数是 `--session-id <uuid>`，label 里有同一个 ID，`--json` 的 `session` 相同；codex 没有）；
  - `lists_stopped_crew_terminals_without_starting`（只调 `ls --all` 和 `get`，不调 `run`、`label`；人读与 `--json` 结构）；
  - `revive_all_resumes_pi_with_full_argv`（完整 argv：原实例名、原 cwd、`--session <id>`、重新生成的系统提示、固定恢复说明；之后 `hc label <旧地址> crew.revived=t9`）；
  - `revive_claude_and_codex_resume_args`（claude `--resume <id>`；codex 找到会话时 `resume <id>`，找不到时 `resume --last`，stderr 有说明）；
  - `missing_session_file_exits_1_with_hint`（不调 `run`，stderr 含 `hint: ` 和 `crew run`）；
  - `live_same_name_skipped`、`already_revived_ignored`、`unknown_name_exits_1_with_hint`、`missing_report_to_refused`；
  - `revive_dry_run_prints_argv_no_start`；
  - `revive_carries_crew_labels_to_new_terminal`（dry-run `--json` 的 argv 与真正上岗的 `hc run` 完整 argv：旧 label 排在 `crew.session` 之后、按键排序，非 `crew.` 前缀的不带）；
  - `project_changed_not_revived_others_are`（只列出 exit 0、`--json` status `project_changed` 与完整 error/hint；`--all` 时另一条照常上岗和打 `crew.revived`，这一条不 `run`，整体 exit 1 + hint）；
  - `other_home_terminals_not_listed_or_revived`（另一 home 的同名员工、本 home 不存在的员工：列表、`--json` 只含本 home 的；点名它们 exit 1，stderr 全文含所属 home 与 hint，不 `run`；`--all` 的完整 `hc run` argv 只接回本 home 的）。
- 实测（报告附证据）：私有 `HC_SESSION` 下用真实 hc + 假 agent 走一遍「上岗 → 杀 holder/core 造出 `stopped_by_restart` → `crew revive` 列出 → `--all` 上岗 → 旧终端带 `crew.revived`」；用真实 pi 验证一次「`--session-id` 上岗 → 退出 → `--session <id>` 接回后能看到上一轮对话」。

#### 风险与未验证项

- codex `resume --last -- <msg>` 里的 `<msg>` 是否被当成提示（而不是会话名）未实测（本机只验证了参数能解析）；codex 找不到会话的情况本来就少（它在上岗后几秒内就写会话文件）。
- 真实 claude、codex 的恢复未实测（要花钱调模型），只用假 agent 断言 argv。
