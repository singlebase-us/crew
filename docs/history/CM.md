> PLAN §4.20 在 2026-11-27 瘦身前的原文（基于 `bbd4ddd`），原样保留作历史记录：不再维护，里面的路径、测试名、行号可能已经过时。现行契约见 `docs/PLAN.md` §4.20。

### 4.20 CM：`crew brief` 与 pi 的 Commander 模式

依据：DESIGN 第 22 条（Commander 走 skill + CLI，pi 上另有 crew 自带的扩展增强）。要解决的问题：Commander 会话压缩后丢掉当前状态（谁在岗、各自的任务和报告在哪）。用户 2026-11-26 决定：第一步**不做工具拦截**（不拦 edit/write/bash、`hc kill`），**不注入 teamup 精简版**；第二步（同日决定）只补 teamup 铁律段注入，工具拦截继续推迟；第三步（同日决定方案 A，2026-11-27 改做法）：不经 `crew run`、直接 `pi --commander` 时，扩展读 crew 预渲染的 Commander 系统提示放进 section，不在运行时调 crew 取提示；开局不再注入 `crew brief`、压缩摘要不再拼在岗员工块；扩展和 `crew brief` 都不读任何任务工具，只读 crew 自己的数据和 hc label。

**`crew brief [--all] [--json]`**（只读，不过 `session::check_write`）

- `src/brief.rs`（第 3 层）：`collect(home, all)` 先 `hc ls --json --label crew=1`，再对每个终端 `hc get <addr> --json` 取 label（hc 0.1.21 的 `ls` 不带 label）；`assemble(listed, get, belongs, caller, live)` 是纯函数（调用者地址与在线终端集合都是参数），跳过远端地址和不属于当前数据目录的终端，员工名取 label `crew.staff`，缺了取 argv 里的 `CREW_STAFF=`；单个 `get` 失败只丢 label，不丢这一行。
- 默认只列**调用者自己派出去的**实例（用户 2026-11-26 决定）：调用者终端取 `HC_TERMINAL_ID`，没有就沿祖先进程找（`hc::caller_terminal`，与 `caller_staff` 同一个找法，同样要求终端启动时的 `CREW_HOME` 等于当前数据目录；**不**按员工名判断）；实例的 `parent`（`hc ls` 里就有）等于调用者地址时列。`parent` 是另一个**还在线**的终端（别的 Commander）时不列，计入 `hidden`。`parent` 为空（`hc connect` 派活、手开的终端）或 parent 已不在线的实例是**孤儿**，照列并标 `orphan: true`——Commander 轮换会话（teamup §3）后旧终端已结束，新会话靠这一条接手旧员工。parent 是否还在线用一次 `hc ls --json`（不带 `--all`、不带 label）拿在线地址集合，不为每个 parent 单独 `hc get`。调用者不在任何 hc 终端里（或那个终端属于别的数据目录）时退回列全部，并在 stderr 写一行说明（不是错误，exit 0）。`--all` 跳过派活过滤，归属过滤与远端过滤照旧（等于改动前的行为）。
- 归属判据（`hc::TerminalInfo::belongs_to`，lint 的验收提示同用）：`hc get` 的 argv 是 env 包装（首项文件名 `env`）且其中有 `CREW_HOME=` 时，与当前 `CREW_HOME` 比 canonicalize 后的路径（`crew run` 在 unix 上总会写）；没有（`hc connect` 派活、非 env 包装启动）时看员工（label `crew.staff`，缺了取 `CREW_STAFF=`）是否有 `<CREW_HOME>/staff/<名字>/profile.toml`；员工名非法算不属于；`get` 失败或连员工名都没有时看不出归属，照列。临时 `CREW_HOME` 下验证时因此看不到真实在岗实例；身份判断 `hc::caller_staff` 用同一个 `env_var("CREW_HOME")` 读法。`ls` 失败是 exit 3，hint 指向 `hc --version` / `CREW_HC` / `hc ls --json`。
- 字段：`address`、`instance`（终端名）、`staff`、`status`、`cwd`、`task` / `report` / `branch`（label `crew.task` / `crew.report` / `crew.branch`，由 Commander 用 `hc label` 打）、`orphan`（见上）；缺的是 `null`。另有 `dispatched_by`（调用者地址；`--all` 或退回列全部时 `null`）与 `hidden`（被派活关系滤掉的条数；`--all` 时 0）。人读格式首行 `on duty: N (dispatched by t12j; --all shows N)` 或 `on duty: N (all instances)`（前者括号里是 N + hidden，免得以为员工丢了），每个实例一行 `地址  员工 (实例)  状态  cwd`，孤儿行尾加 `[orphan]`，下面缩进列 branch / task / report。
- 测试：`brief::tests::own_dispatch_is_listed_others_hidden_and_orphans_marked`、`all_lists_every_instance`、`terminals_of_another_crew_home_are_dropped`（别的数据目录的实例不算 `hidden`）、`render_lists_paths_under_each_instance`、`render_says_when_nothing_is_filtered`；`tests/cli_brief.rs`（fake hc 的 `FAKE_HC_LS_REPLY` / `FAKE_HC_LS_LABEL_REPLY` + `FAKE_HC_GET_DIR`，`HC_TERMINAL_ID` 造调用者）：`brief_lists_own_dispatch_and_marks_orphans`、`brief_json_shape_with_dispatch_filter`、`brief_all_lists_other_commanders_staff`、`brief_filters_by_parent_and_lists_live_terminals_once`、`brief_outside_hc_terminal_lists_everything_with_a_note`、`brief_skips_instances_of_another_crew_home`；`hc::tests::env_var_reads_only_the_env_wrapper`、`belongs_to_compares_crew_home_then_staff_dir`。

**pi 扩展 `pi-extension/`**（pi package `crew-pi-commander`，入口 `src/index.ts`）

- 纯函数在 `src/commander.ts`（不引 pi 的包，`make web-test` 用 `node --test` 跑 `src/commander.test.ts`）；pi 胶水在 `src/index.ts`；根 `tsc` 用 `src/pi-shim.d.ts` 里手写的最小 pi 类型，用到新 API 时同步补。
- 开关：`--commander` flag 和 `/commander [on|off|status]`，默认关；状态用 `pi.appendEntry("crew-commander", {enabled})` 存进 session，resume 后按分支上最后一条恢复。开机顺序：flag > session 里的状态 > `CREW_STAFF` 的员工 `role = "commander"`（`crew staff <name> --json`）。`CREW_STAFF` 指向 role 不是 commander（或读不出 role）的员工时一律拒绝开启。
- 状态栏：`session_start` 与 `agent_settled` 时跑 `crew brief --json`，刷新 `Commander · N on duty`（只在界面上）。第一步原先还把 brief 块作为消息放进上下文、压缩时拼在摘要最前，第三步删除（用户 2026-11-27 决定，见第三步「去掉开局 brief」）。
- 安装：**自动加载**（用户 2026-11-26 决定，不另起 `crew setup`、不写用户的 pi 设置）。`role = "commander"` 的 pi 员工经 `crew run`（派活、前台交互、`crew revive`，都走 `run::plan`）上岗时，`agent::pi::write_commander` 把 `include_str!` 嵌进二进制的 `pi-extension/src/commander.ts`、`index.ts` 逐个经 `fsutil::write_atomic` 写到 `<CREW_HOME>/cache/pi-commander/`（先写被引用的 `commander.ts`，所有 commander 员工共用，每次上岗覆盖成当前二进制的版本），在 MCP 扩展的 `-e` 之后追加 `-e <CREW_HOME>/cache/pi-commander/index.ts`。pi 1.6.1 经 jiti 直接加载 `.ts`，入口按相对路径引 `./commander.ts`，`@earendil-works/pi-coding-agent` 由 pi 映射，不需要 `package.json` 或 `node_modules`。claude / codex、`role = staff` 的 argv 不变。不经 `crew run` 的 pi 会话仍可手动 `pi install <仓库>/pi-extension` 或单次 `pi -e <仓库>/pi-extension`。
- crew 路径：自动加载时 env 包装另加 `CREW_BIN=<current_exe 的规范化路径>`（与 MCP 注册的 command 同源），扩展的 `crewCommand` 优先用它调 `crew staff` / `crew brief`，没有时退回 PATH 上的 `crew`。
- 重复加载（用户已 `pi install` 同一扩展）：实测 pi 1.6.1 对两个扩展注册同名 flag 报 `Flag "--commander" conflicts with <另一份路径>` 并退出（`/commander` 同名命令则被改名成 `/commander:1`、`/commander:2`）。处理：入口先 `claimOnce(globalThis)`，同一进程里已有副本认领就什么都不注册；认领在 `session_shutdown`（`/reload`、换会话前都会发）时释放。命令行 `-e` 先于已安装的包加载（pi `resource-loader` 的 `mergePaths(cli, 已安装)`），所以生效的是 crew 写出、与二进制同版本的那份。crew 不去读用户的 pi 设置检测是否已安装：设置可能在项目级、包可能来自 git / npm，检测不可靠。限制：没有这道判断的旧副本（本节第一步时 `pi install` 的）排在后面仍会冲突，更新仓库即可（本地路径的包原地引用）。
- 测试：`agent::pi::tests::commander_extension_after_mcp_extension_with_crew_bin`、`commander_files_are_the_embedded_sources`、`only_commander_role_wants_the_extension`；`cli_run::commander_pi_loads_embedded_commander_extension`、`commander_role_leaves_claude_and_codex_argv_unchanged`、`interactive_commander_loads_commander_extension`（完整 argv；缓存文件与 `include_str!` 相同），`cli_run::pi_argv_through_fake_hc` 断言 staff 不写 `cache/pi-commander/`；`pi-extension/src/commander.test.ts` 的 `claimOnce`、`crewCommand`。

**第二步：teamup 铁律注入**（用户 2026-11-26 决定）

- 要解决的问题：Commander 会话压缩后只剩在岗员工块，铁律（不亲自写业务代码、派活不阻塞等）跟着丢了；别的 agent 靠用户自装的 teamup skill，内容可能是旧版本。
- 来源只有一份（DESIGN 第 22 条）：`skills/teamup/SKILL.md` 里用 `<!-- crew:teamup-brief:begin -->` / `<!-- crew:teamup-brief:end -->` 两行标记圈出「压缩后先重读本手册」段和 `## 铁律` 8 条。`agent::pi` 用 `include_str!` 把手册编进二进制，`teamup_brief` 切出标记之间的原文，前面加一行抬头（只带手册的 `version`，不读用户自装的 teamup），约 650 字。标记缺失或中间为空时报错（打包错误，不静默少注入）。
- 落盘与传递：`write_commander` 先写 `<CREW_HOME>/cache/pi-commander/teamup.md`，再写扩展源码；env 包装在 `CREW_BIN` 之后加 `CREW_TEAMUP_BRIEF=<同目录的 teamup.md 绝对路径>`。只有 `role = "commander"` 的 pi 员工有，claude / codex 的 argv 不变。
- 注入：扩展在 `before_agent_start` 里把文件内容放进 `event.systemPromptOptions.sections.crew_teamup`（不放 `preamble`，不返回 `systemPrompt` / `message`）；Commander 关着时删掉这个 section。文件在第一次用到时读一次并缓存；读不到或是空文件时给一次 warning、不注入。手装的扩展没有 `CREW_TEAMUP_BRIEF`，第三步改读 `<CREW_HOME>/cache/pi-commander/teamup.md`（由预渲染一起写出）。
- 开销：pi 按 section 名比对（`diffSystemPromptSections`），内容是静态文本，第一次运行补一条系统补丁，之后每次 0；不破坏缓存前缀。
- 测试：`agent::pi::tests::commander_extension_gets_the_teamup_brief_path`、`teamup_brief_is_the_marked_slice`、`teamup_brief_keeps_the_eight_rules`、`teamup_brief_fits_the_budget`、`teamup_brief_without_markers_is_an_error`、`commander_writes_the_teamup_brief`；`cli_run::commander_pi_loads_embedded_commander_extension`（`teamup.md` 的抬头与版本）、`interactive_commander_loads_commander_extension`（env 与文件）；`pi-extension/src/commander.test.ts` 的 `commander_on_injects_the_teamup_section`、`commander_off_removes_the_teamup_section`、`plain_session_leaves_the_prompt_untouched`、`missing_brief_file_injects_nothing`。

**第三步：直接 `pi --commander` 的完整上下文**（用户 2026-11-26 选方案 A；2026-11-27 改为预渲染文件、去掉开局 brief）

- 要解决的问题：用户实际的用法是直接 `pi --commander`，扩展来自 `~/.pi/agent/settings.json` 的 `packages`（本地路径原地引用仓库的 `pi-extension/`），不经 `crew run`。进程里没有 `CREW_STAFF`、`CREW_TEAMUP_BRIEF`，Commander 的档案、记忆和铁律段都进不了系统提示。
- 用户 2026-11-27 的两条决定：①扩展**不在运行时调用任何 crew 命令**取系统提示，改读 crew 预先渲染好的文件；②在岗状态会变，**开局不再把 `crew brief` 放进上下文，压缩摘要也不再拼在岗员工块**，Commander 需要时自己跑 `crew brief`；状态栏保留（只在界面上）。
- 用户 2026-11-27 的第二批决定（全部按推荐）：③Commander 的系统提示不含成员规程和「本次会话」段（见下）；④直接 `pi --commander` 的写操作记成人（没有 `crew.staff` label）；⑤主仓库外的 worktree 拿不到只对该项目注入的记忆（见「按 cwd 选文件」）；⑥**扩展不判断过期**，过期只由 crew 侧判断并提示；⑦实测按本节「实测」的开销授权，实现合并前由 tester 做。
- 做法：crew 在 Commander 的数据变化时把它的系统提示渲染到 `<CREW_HOME>/cache/pi-commander/prompts/`，每个项目一份，外加一份不带项目的；扩展在 `before_agent_start` 同步读文件，放进 section `crew_commander`，铁律段仍是第二步的 `teamup.md`、section `crew_teamup`。拼装只有一份：`crew run` 与预渲染调同一个函数。section 在系统提示里，压缩不删。

备选与取舍：

| 方案 | 代价 | 回滚 | 为什么不选 / 选 |
|---|---|---|---|
| 什么都不改 | 0 | — | 用户的实际用法下没有规则和档案，正是要解决的问题 |
| 扩展开会话时调 `crew prompt --json`（本步第一版，15681b0） | 一个只读子命令；扩展多一次 `pi.exec` 和超时、旧版 crew、PATH 等出错分支 | 删扩展里的调用 | 不选：用户 2026-11-27 否决（「不用再调用命令这么麻烦」） |
| 扩展自己读 `~/.crew/staff/<名字>/` 原始文件拼提示 | 不加 crew 代码 | 删扩展代码 | 不选：拼装、记忆过滤、项目识别要在 TypeScript 里再写一份，和 `crew run` 必然漂移 |
| **crew 预渲染到文件，扩展只读文件（选定）** | 一个缓存模块 + 写入路径上的刷新调用 + crew 侧过期检测 | 扩展不读就是第二步的行为；缓存目录可整个删掉 | 扩展里只有「按 cwd 选文件、放 section」两个纯函数，不判过期；内容与 `crew run` 同源 |

**拼装只有一份**

- 从 `run::plan` 里把「读档案 → 读规程、`PROFILE.md`、`memory.toml`（§4.22 提交 4 合并前还有交接，保证 `cli_run::*` 不变）→ 定 `title` / `today`」抽成 `launch::run::Sources::load(home, &staff, project: Option<&Project>, env) -> Result<Sources>`，渲染是 `Sources::render(&self, vars) -> Result<String>`（内部就是现在的 `prompt::system_prompt`）。名字校验与 `available_in` 留在 `plan` 里（预渲染不经过它们）。`run::plan` 改为调用这两个函数，其余部分（agent 参数、skill、MCP、hc）不动，`cli_run::*`、`run::tests::*` 的期望值一字不改（第 1 个提交）。
- `project = None` 只给预渲染的「不带项目」那份用：记忆只取不带 `project` 的条目。

**Commander 的提示不含成员规程（用户 2026-11-27 决定）**

- 问题：`prompts/protocol.md` 是给员工的（「不启动子 agent（含 `hc run`）」「完成后 `hc send` 回报」），和 Commander 的职责冲突；DESIGN 第 22 条已写明「Commander 规程只写在 teamup skill 一处」。
- 做法：`role = "commander"` 时 `Sources::render` 只放「你的档案 → 你的记忆」两段，不放「成员规程」和「本次会话」（后者说的是规程里两条不适用，Commander 用不上）；行为规则由 `crew_teamup` 段给。`crew run commander`（任何 agent）同样生效，因为两边调同一个函数。副作用：提示里不再出现 `{project_root}`、`{instance}`，「不带项目」那份才有意义（见下）。
- 影响的测试：`cli_run::commander_pi_loads_embedded_commander_extension`、`commander_role_leaves_claude_and_codex_argv_unchanged`、`interactive_commander_loads_commander_extension` 的期望系统提示改成 Commander 版（`with_commander` 旁加 `commander_system_prompt`）；新增 `prompt::tests::commander_prompt_has_no_protocol_or_session_section`、`staff_prompt_keeps_the_protocol`。

**文件布局**（`<CREW_HOME>/cache/pi-commander/`，`index.ts`、`commander.ts`、`teamup.md` 是第二步已有的）

```text
prompts/
  index.json                  # 全部 commander 的目录，扩展只读这一个入口
  <员工名>/_.md               # 不带项目：scope = global 的 commander 才有
  <员工名>/<project-key>.md   # 每个项目一份
  .lock                       # 刷新时的文件锁（fsutil）
```

- `index.json`（`format` 不认识时扩展提示「更新 crew 仓库」并不注入）：

  ```json
  {"format": 1,
   "crew_exe": {"path": "/home/u/.cargo/bin/crew", "size": 12345678, "mtime_ns": "1764200000123456789"},
   "teamup": {"file": "../teamup.md", "version": "2.13.0"},
   "commanders": [
     {"staff": "commander",
      "prompts": [
        {"root": null, "file": "commander/_.md", "chars": 2493, "valid_until": null,
         "sources": [{"path": "/home/u/.crew/staff/commander/profile.toml", "size": 512, "mtime_ns": "…"}, "…"]},
        {"root": "/home/u/crew-rs", "file": "commander/home-u-crew_rs.md", "chars": 4100, "valid_until": "2026-12-31",
         "sources": ["…", {"path": "/home/u/.crew/staff/commander/memory.toml", "size": 2048, "mtime_ns": "…"}]},
        {"root": "/home/u/big", "file": null, "error": "the system prompt has 25000 characters, …"}],
      "mcp": [{"name": "kanzo", "config": {"url": "http://localhost:4242/mcp", "exposure": "direct"}}]}]}
  ```

  `sources` 是渲染时读过的文件：`profile.toml`、`PROFILE.md`、`memory.toml`、员工私有 `mcp.toml`，档案 `mcp` 非空时再加 `config.toml`（第四步；不存在时 `size`/`mtime_ns` 为 `null`，之后出现了也算过期）；Commander 的提示不含成员规程，所以没有 `<CREW_HOME>/protocol.md`。`sources`、`valid_until`、`crew_exe` 只给 crew 侧判过期用，扩展不读。`mtime_ns` 写成字符串（超出 JS 安全整数）。`valid_until` 是这份文件里注入的记忆最早的 `until`，过了这天就有条目该过期。
- 选哪几个项目：未过期记忆的 `project` ∪ `scope = "project"` 时 profile 的 `projects`；目录不存在的跳过；每个路径过一次 `Project::detect`（按项目根去重，cwd 取项目根）。`scope = "global"` 另加 `_.md`。
- 不选的布局：一份公共文件 + 每项目只放该项目记忆的增量文件（省空间，但扩展要拼接，和 `crew run` 的「同一份」断言失效；单份约 2500–5000 字，项目数是个位数，不值得）。

**按 cwd 选文件（扩展里的纯函数 `pickPrompt(index, cwd, platform)`）**

- 候选员工：`prompts` 里有一条「`root` 等于 cwd 或是 cwd 的上级目录（按路径分量比较；Windows 不区分大小写、`\` 与 `/` 等同）」或 `root = null` 的员工。cwd 先 `realpathSync`。
- 恰好一个员工：取它 `root` 最长的那条，没有就用 `root = null` 那条。多于一个：不注入 `crew_commander`，提示 `more than one commander is available here (a, b); limit their projects in profile.toml`。一个都没有：提示 `no commander is available here`。命中的条目 `file = null`：提示它的 `error`、不注入。
- 不在扩展里重写项目识别（git 主仓库根等），只做前缀匹配。代价：主仓库目录之外的 worktree（如 `crew-rs-wt/…`）匹配不到项目，退回 `_.md`（没有只对该项目注入的记忆）；teamup 的约定是 Commander 坐在主仓库根，写进 pi.md 局限。
- 不再需要 `--commander-staff`：第一版用它在多个 commander 之间选，现在由 profile 的 `scope` / `projects` 决定谁在哪里可用；同一目录有两个可用的 commander 时让用户改 profile，不加 flag、环境变量或 `/commander use`（多一个入口就多一种优先级要测；真实数据只有一个 commander）。

**什么时候渲染（crew 侧 `launch::commander_prompt`，第 3 层）**

- `refresh(home, staff) -> Vec<String>`：在 `prompts/.lock` 下（`fsutil` 文件锁，两个员工并发刷新不丢 `index.json` 的条目）读该员工最新数据 → 渲染每个项目 → 逐个 `fsutil::write_atomic` → 最后写 `index.json`；同时写 `teamup.md`（与 `write_commander` 同一个函数）。员工已不是 commander（改了 `role`、被归档）时删掉它的目录和条目。**从不返回 Err**：单个项目渲染失败（超限）写成带 `error` 的条目，IO 失败收集成警告字符串；调用方只写 stderr，原来的写入照常成功、退出码不变。
- 调用点（写入成功、锁已释放之后）：
  - 记忆：`cli/mem.rs`、`mcp/tools.rs`、`serve/staff_api.rs` 里 `memory::add`、`update_if`、`retire` / `retire_if`、`memlog::undo` 之后。
  - 档案：`serve/staff_api.rs` 的 `manage::save_profile_md`、`edit_profile`、`hire_checked`、`archive` 之后；`cli/hire.rs` 之后。
  - `crew run`：`run::plan` 里员工 `role = "commander"` 时（任何 agent，`--dry-run` 也写，与 `write_commander` 一致）。
  - 只对 `role = "commander"` 的员工做事（其余员工的调用读一次 `profile.toml` 就返回）；员工经 MCP 写自己的记忆时因此什么都不写。
- 防漏：`arch_tests::commander_data_writes_refresh_prompt_cache`：`src/cli`、`src/mcp`、`src/serve`、`src/launch/accept.rs` 里出现上面任一写函数调用的文件，必须同时出现 `commander_prompt::refresh(`。
- 会过期的情况与兜底：
  - 用户在编辑器里改 `PROFILE.md` / `profile.toml` / `memory.toml`、记忆到了 `until`、crew 升级（`crew_exe` 的 `size` / `mtime_ns` 变了，`teamup.md` 可能是旧版本）。
  - 判据只在 Rust 侧实现一次：`commander_prompt::stale(home) -> Vec<Stale>`，`sources` 里任一文件的 `size` / `mtime_ns` 与记录不同（含不存在 ↔ 存在），或今天晚于 `valid_until`，或 `crew_exe` 变了。
  - 扩展**不判断过期**（用户 2026-11-27 决定）：只读 `index.json`、选文件、注入，不比对 `sources` / `crew_exe` / `valid_until`，不提示。代价：用户在编辑器里改了档案（或记忆到期、crew 升级）之后，到下一次跑 `crew brief`（或 `crew lint`、`crew prompt`）之前没有任何提示，这段时间 pi 注入的是旧内容。换来的是 TS 里不再有第二份判据和同一组用例要两边维护。
  - `crew brief`：过期时 stderr 一行 `crew: the pre-rendered Commander prompt is stale (<原因>)` + `hint: run crew prompt --write, then /reload in pi`，`--json` 结构不变、退出码不变。brief 不顺手重渲染：它是只读命令，状态栏每回合都在调它。Commander 按铁律段派活前要跑 `crew brief`，所以模型也会看到这一行。
  - `crew lint`：同一判据报一条 warning。
- **`crew prompt [--write] [--json]`**：不带 `--write` 只读，列出 `index.json` 里每份文件的员工、项目根、字数、是否过期及原因（人读一行一份；`--json` 是 `{"prompts": [{"staff", "root", "file", "chars", "error", "stale": [<原因>]}]}`），可以在员工会话里跑。`--write` 对全部 `role = "commander"` 员工跑 `refresh`，输出同上；过 `session::check_write`（员工会话拒绝）。退出码：0；有条目渲染失败时 1（hint 指向超限的那一段，与 `crew run` 的拒绝同文）；2 用法错误。

**注入方式与缓存（扩展）**

- 判据不变：`CREW_STAFF` 非空（`Identity.kind === "staff"`，经 `crew run` 上岗）时只按第二步从 `CREW_TEAMUP_BRIEF` 注入 `crew_teamup`，**不读** `prompts/`（同一份提示已在 `--append-system-prompt` 里，不重复）。`CREW_STAFF` 为空时走本步。用户在 shell 里 `export CREW_STAFF=<Commander 名>` 再直接启动会被当成经 `crew run`，只有铁律段，写进 pi.md 局限。
- 数据目录：`CREW_HOME` 非空就用它，否则 `os.homedir()/.crew`（与 `CrewHome::resolve` 相同的两步，不算重写业务逻辑）。
- 什么时候读：`session_start`（新会话、resume、`/reload`）清空缓存；Commander 开着时，第一次 `before_agent_start` 同步读 `index.json`、选文件、读文件（不比指纹），读 `teamup.md`（`<目录>/teamup.md`，有 `CREW_TEAMUP_BRIEF` 时以它为准），结果缓存到下一次 `session_start`。会话中途改了记忆或档案，下一次 `session_start` 才进系统提示。
- 怎么放：`applyCommanderSections(event.systemPromptOptions, {commander, teamup}, enabled)` 设或删 `sections.crew_commander`、`sections.crew_teamup`（替代第二步的 `applyTeamupSection`，`crew_teamup` 名字不变，第二步的四个测试改调新函数）。不放 `preamble`，不返回 `systemPrompt`。
- 出错：`index.json` 不存在（从没渲染过）、读不了、不是 JSON、`format` 不认识、选不出员工、文件读不了：各提示一次 `Commander context not injected (<原因>)`，不注入 `crew_commander`；`teamup.md` 单独判断，能读就注入。Commander 模式其余功能照常。不存在时的原因写 `no pre-rendered prompt at <路径>; run crew prompt --write`。
- 缓存前缀：两个 section 在 pi 的 `cwd` 段之后，第一次请求就在首条 system 消息里；之后内容不变，`diffSystemPromptSections` 为空，0 开销；resume 后内容变了，pi 在会话末尾补一条 system 补丁，不改前缀。

**去掉开局 brief 与压缩摘要里的员工块**（用户 2026-11-27）

- `index.ts`：删 `session_start` / `/commander on` 里的 `pi.sendMessage({customType: BRIEF_TYPE, …})`（`refresh(ctx, true)` 改成只刷新状态栏）；删整个 `session_before_compact` 处理（Commander 会话用 pi 默认压缩），连带删 `import { compact }`；`--commander` 的 description 改成 `Start in crew Commander mode (Commander rules and context in the system prompt)`。状态栏在 `session_start` 和 `agent_settled` 时照旧跑 `crew brief --json` 刷新（只进界面）。
- `commander.ts`：删 `BRIEF_TYPE`、`BRIEF_OPEN`、`BRIEF_CLOSE`、`briefBlock`、`stripBrief`、`composeSummary`；`Brief` / `OnDuty` / `statusText` 留给状态栏。
- `commander.test.ts`：删 `briefBlock lists every instance with task and report`、`composeSummary puts the current brief first and drops the old one`；测试员工名 `"assistant"`（57/66/97 行）改 `"commander"`。
- 旧会话里已有的 `crew-brief` 消息留在历史里，不清理。
- teamup 手册（`skills/teamup/SKILL.md`，铁律标记内第 17 行）改成：「**发现自己刚经历过上下文压缩**（…）时，先重读本手册，再接着做。pi 的 Commander 模式会把本段铁律和你的档案、记忆放进系统提示，压缩后仍在；在岗员工不在上下文里，派活、验收前先跑 `crew brief` 看当前状态。别的 agent 什么都不带。」第 51 行「经 `crew run <你的员工名>` 上岗时」改成「经 `crew run <你的员工名>` 上岗、或在 pi 上直接 `pi --commander` 时」。`version` 2.12.3 → 2.13.0（行为变了：上下文里不再有在岗员工块）。铁律段由约 656 字变成约 700 字，仍在 `teamup_brief_fits_the_budget` 的 400–800 内。

**测试**

- crew 侧：`run::tests::sources_render_matches_plan_system_prompt`；`commander_prompt::tests::renders_one_file_per_project_and_a_global_one`、`project_set_comes_from_memory_and_projects`、`over_limit_project_becomes_an_error_entry`、`non_commander_is_removed_from_the_index`、`stale_when_a_source_changes_or_appears`、`stale_after_valid_until`、`stale_when_crew_exe_changes`；`tests/cli_lint.rs::lint_warns_when_commander_prompt_is_stale`；`arch_tests::commander_data_writes_refresh_prompt_cache`；`tests/cli_prompt.rs`：`prompt_file_equals_run_dry_run`（在项目根 `crew run commander --dry-run --json` 的系统提示与 `prompts/commander/<key>.md` 逐字相同，假 pi）、`mem_add_rerenders_commander_prompt`、`staff_mem_add_writes_no_prompt`、`render_failure_keeps_the_write_and_warns`（`PROFILE.md` 超限时 `crew mem add` 仍 exit 0，stderr 有警告，条目带 `error`）、`prompt_lists_stale_entries`、`prompt_write_refused_in_staff_session`、`prompt_json_shape`；`tests/cli_brief.rs::brief_warns_when_commander_prompt_is_stale`；serve 与 MCP 的写入各一条 `*_rerenders_commander_prompt`。
- 扩展侧（`pi-extension/src/commander.test.ts`）：`pick_prompt_takes_the_longest_root_then_global`、`pick_prompt_refuses_two_commanders`、`pick_prompt_without_commander`、`pick_prompt_error_entry_injects_nothing`、`pick_prompt_windows_paths_ignore_case`、`run_session_injects_only_the_teamup_section`、`direct_session_injects_commander_and_teamup`、`commander_off_removes_both_sections`、`unknown_format_injects_nothing`、`crew_home_from_env_else_home_dir`。

**大小**（实测 2026-11-26：`~/.crew/staff/commander/` 拷到临时 `CREW_HOME`，在 `/home/p3g4s/crew-rs` 下 `crew run commander --dry-run --json`；去掉规程后的数是从同一份输出里减出来的）

- 不含成员规程：2493 字 / 5470 字节（档案 2463、记忆 24；Commander 现在没有记忆，所以只会有 `_.md` 一份）。含成员规程：3435 字 / 7494 字节。铁律段约 700 字。合计约 3200 字（含规程约 4100 字），远低于 `TOTAL_MAX_CHARS = 24000`；上限与 `crew run` 共用，不另放宽。

**提交与分工**

| # | 提交 | 内容 | 验收 | 建议 |
|---|---|---|---|---|
| 1 | `refactor(launch): 抽出 Sources，crew run 与预渲染共用拼装` | `Sources::load/render`，`run::plan` 改调它 | `sources_render_matches_plan_system_prompt` 通过；`tests/cli_run.rs` 无 diff；`make check` exit 0 | senior-be |
| 2 | `feat(launch): 预渲染 Commander 的系统提示` | `launch::commander_prompt`、全部调用点、`crew prompt`、brief / lint 的过期提示、arch 测试 | 上面 crew 侧测试名全部存在且通过；`make check` exit 0 | senior-be（接着 1） |
| 3 | `feat(launch): Commander 的系统提示不含成员规程` | `role = "commander"` 时不渲染「成员规程」「本次会话」；`cli_run` 三条 commander 测试改期望值，加两条 `prompt::tests` | 上面「影响的测试」改完通过；`make check` exit 0 | senior-be |
| 4 | `feat(pi-extension): 不再注入 crew brief、压缩用 pi 默认摘要` | 上一节的删除 + 测试员工名改 `commander` | `make web-test`、`pnpm exec tsc --noEmit` exit 0；`grep -n 'briefBlock\|composeSummary\|BRIEF_TYPE' pi-extension/src` 无输出 | junior-be |
| 5 | `feat(pi-extension): 直接 pi --commander 读预渲染的 Commander 提示` | `pickPrompt`、`applyCommanderSections`、胶水（不判过期）；`pi-shim.d.ts` 按需补类型 | 扩展侧测试名全部存在且通过；同上两条命令 exit 0 | junior-be（接着 4） |
| 6 | `docs: 直接 pi --commander 的实测与手册` | teamup 两句 + `version`；pi.md 去掉「计划」并更新「最后核对」；DESIGN 由 Commander 改 | 下面实测全部有证据 | tester 实测，Commander 改文档 |

顺序：1 → 2 → 3；4 独立；5 可以早于 2 合并（没有 `index.json` 时按「出错」提示一次，其余照常）。

**实测（第 6 个提交前，在直接 `pi --commander` 的启动方式下做）**

- 授权：用户 2026-11-27 按下面的「预计开销」授权，实现合并前由 tester 做。
- 前提：1–5 在分支上，`make check` exit 0，`cargo build`。不 `cargo install`、不写真实 `~/.crew`：`T=$(mktemp -d)`，把 `~/.crew/staff/commander/` 拷到 `$T/staff/commander/`，以下都带 `CREW_HOME=$T`。扩展用 `-e <wt>/pi-extension`（用户 settings 里那份照常加载，`claimOnce` 让命令行这份生效）。会话文件放 `--session-dir <报告目录>/pi-sessions`，不进 `~/.pi`。在不带 `crew=1` label 的终端里跑。
- 步骤：
  1. `cd /home/p3g4s/crew-rs && CREW_HOME=$T <wt>/target/debug/crew mem commander add --title "实测：只在 crew-rs 注入" --project /home/p3g4s/crew-rs "实测用记忆"`：顺带验证写入后自动渲染，`$T/cache/pi-commander/prompts/index.json` 出现 `root = /home/p3g4s/crew-rs` 的条目。
  2. `CREW_HOME=$T CREW_BIN=<wt>/target/debug/crew pi -e <wt>/pi-extension --session-dir <报告目录>/pi-sessions --commander`（`--commander` 后面不要紧跟消息，见 pi.md 局限）；发「只回复 OK」；手动 `/compact`；再发一条；退出。
  3. 取证（`S=<报告目录>/pi-sessions/*.jsonl`）：
     - `jq -c 'select(.type=="message" and .message.role=="system") | .message.sections | keys' $S` 第一行含 `crew_commander`、`crew_teamup`，压缩前没有第二条带这两个键的补丁。
     - 去掉首尾标签的 `crew_commander` 与 `$T/cache/pi-commander/prompts/commander/home-p3g4s-crew_rs.md` `diff` 无输出，正文含 `## 你的档案`、`## 你的记忆` 和「实测用记忆」；`crew_teamup` 含 `## 铁律` 和「先跑 `crew brief`」。
     - `jq -c 'select(.type=="compaction") | .systemMessage.sections | keys' $S` 仍含这两个键。
     - `jq -c 'select(.type=="custom_message" and .customType=="crew-brief")' $S` 无输出；压缩条目的 `summary` 不以 `<crew-brief>` 开头。
     - 压缩后那条 assistant 消息的 `usage.cacheRead` > 0。
  4. 过期（只验 crew 侧，不开 pi）：`echo >> $T/staff/commander/PROFILE.md` 后，`CREW_HOME=$T <wt>/target/debug/crew brief` 的 stderr 有 `crew: the pre-rendered Commander prompt is stale (…PROFILE.md…)` 和 `hint: run crew prompt --write, then /reload in pi`，退出码 0；`CREW_HOME=$T <wt>/target/debug/crew prompt --write` 后再跑 `crew brief`，stderr 不再有这一行。
- 预计开销：上限按两次短会话估（步骤 4 不再开 pi，实际是一次会话加一次 `/compact`）。首个请求约 1.5 万输入 token（pi 自带提示、skill 列表、`AGENTS.md`，加约 3 千 token 的 crew 段），合计约 6 万输入 token（过半命中缓存）、3 千输出 token，约 15 分钟。可以加 `--model` 换便宜模型，不影响取证。
- 合并并 `cargo install` 之后（用户授权），用户照常直接 `pi --commander`（真实 `~/.crew`，第一次之前先 `crew prompt --write` 或任一次 Commander 写入），用同样的 `jq` 复核。

**第四步：直接 `pi --commander` 也注册额外 MCP 服务器**（2026-11-27 用户要求：直接起 pi 时 `/reload` 后也没有 `mcp__kanzo__*`）

- 数据：`crew prompt --write`（及第三步的全部刷新点）在 `index.json` 的 commander 条目里加 `mcp: [{name, config}]`，用与 `run::plan` 相同的 `mcpconf::resolve`（私有 `mcp.toml` 全部 + 档案 `mcp` 按引用顺序），`config` 就是 `ServerDef` 的序列化，与 `crew run` 写进 `registerMcpServer` 的逐字段相同（含 `exposure`、`toolExposure`，后者保持声明顺序）；没有服务器时不写这个键。解析失败（config.toml / mcp.toml 坏了、引用了未定义的服务器）写 `mcp_error`（只有 message）、`mcp` 为空，stderr 一条 `crew: the MCP servers of <员工> were not pre-rendered, so direct pi --commander will not register them: …`，提示照常渲染，`crew prompt --write` 的退出码不变。`format` 仍是 1：新键可选，旧扩展忽略、旧 index 照读。
- 过期：每份提示的 `sources` 加员工私有 `mcp.toml`（总是），档案 `mcp` 非空时再加 `config.toml`（不引用共享池时改 `skill_paths` 不算过期）。crew 不写这两个文件，用户手改后由 `crew brief` / `lint` / `prompt` 照第三步提示 `run crew prompt --write, then /reload in pi`。
- 不注册 `crew` 记忆服务器：直接 `pi --commander` 的会话没有 `crew.staff` label，身份是人（第三步决定 ④），人用 CLI 读写任何员工的记忆；注册 `crew mcp --staff <commander>` 会让模型以 commander 员工的身份写记忆，与日志里「人」的记法冲突。
- 扩展：Commander 开着且身份是 plain（没有 `CREW_STAFF`）时，按 cwd 选出的那个 commander（与选提示同一判据；它这份提示渲染失败也照样注册）的 `mcp` 逐个 `pi.registerMcpServer(name, config)`；`CREW_STAFF` 非空时不读 `index.json`，不注册（`crew run` 写的扩展已注册，避免同名被另一个扩展占用而抛错）。同步时机：`session_start`（开局即注册，服务器后台连接）、`/commander on`、每次 `before_agent_start`（无变化不动）；`/commander off` 与开局未开启时 `pi.unregisterMcpServer` 撤掉本扩展注册过的。判定写成纯函数 `commanderServers`（校验条目，提示里不回显配置）与 `planMcp`（已注册 vs 想要 → 注册 / 注销）。注册抛错（名字被别的扩展占用等）提示一次 `MCP server <名字> not registered (<pi 的报错>)`，不重试。
- 实测（pi 1.6.1，`-ne -e builtin:mcp -e <测试扩展>`，`pi -p` 让模型调 `mcp__kanzo__list_projects`）：在扩展加载时、`session_start`、第一次 `before_agent_start` 注册，三者都在本会话第一回合就出现在 `pi.getActiveTools()` 里且调用成功；在 `before_agent_start` 里 `unregisterMcpServer` 后本回合工具消失。用真实扩展再测（`pi -p` 多条消息）：会话中途 `/commander on` 注册后紧跟的那一回合还没有工具（只有开局第一次提问会等 `direct` 服务器连上），再下一回合有；`/commander off` 后下一回合没有。
- 测试：`commander_prompt::tests::mcp_servers_written_with_the_run_order_and_config`、`no_mcp_keeps_the_index_entry_shape`、`unresolvable_mcp_is_recorded_and_warned_but_prompts_still_written`、`stale_when_mcp_sources_change`、`config_toml_is_no_source_without_mcp_refs`；`tests/cli_prompt.rs::index_mcp_equals_run_extension_servers`（与 `crew run --dry-run` 写的扩展逐个服务器相同、不含 `crew`）；`pi-extension/src/commander.test.ts` 的 `direct_session_registers_the_commander_servers`、`run_session_registers_no_servers`、`servers_follow_the_commander_even_when_its_prompt_failed`、`commander_servers_reports_errors_without_config`、`plan_mcp_registers_changes_and_unregisters_the_rest`。
- 用户升级后：装新 crew，跑一次 `crew prompt --write`（或任一次 Commander 写入）写出 `mcp`，pi 里 `/reload`。手装的扩展（`pi install` 指向 `pi-extension/` 或 `<CREW_HOME>/cache/pi-commander/`）要换成新源码：本地路径的包原地引用，更新仓库或让 `crew run` 一个 commander 重写缓存目录即可。

**待定（做之前回报 Commander）**

- 工具拦截（用户决定推迟）。

**验收**：`make check` exit 0；真实 pi 1.6.1 实测 `/commander` 开启、staff 会话拒绝、resume 后仍开启；第三步按上面「实测」一节（证据在报告目录，不进仓库）；第四步实测直接 `pi --commander` 时模型直接看到并调用 `mcp__kanzo__*`。
