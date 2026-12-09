# ADR 0008：接入 opencode 作为一个 agent

- 状态：**已接受**（2026-12-09；起草 architect，拍板见 §9：Q1、Q2、Q3 用户决定，Q4、Q5 Commander 决定）。同日按 senior-be 评审（`~/.crew/reports/opencode-adapter-review.md`：P0×1、P1×7、P2×12）修订，逐条对照见报告 §9。DESIGN / PLAN / AGENTS.md 的改动写在附录 A–C，由实施第 D0 步落进那几份文件。编号说明：0007 已被 hc 安装占用，dsh 适配的草稿以后再让号；本 ADR 用 0008，PLAN 新节用 §4.38。
- 范围：主 crate 新增 agent `opencode`（`src/agent/opencode.rs`、`src/launch/opencode_dir.rs` 与接线），Linux / macOS / WSL2 / **原生 Windows** 同一版支持；crew 自带一个 opencode 插件（TS，`include_str!` 进二进制）；`crew agents` 多一行；`crew revive` 能接回 opencode 会话；网页 agent 列表与员工表单跟着改。**不动**：hc、桌面外壳、`~/.config/opencode`（只读）；`~/.local/share/opencode`、`~/.local/state/opencode` crew 不碰，opencode 自己运行时照常写（§5）。**不加** crate 依赖。
- 关联：DESIGN 第 7、11、16、17、20、22、27 条与「启动适配」表；PLAN §2（不加依赖）、§3.4、§3.5、§3.6、§4.11、§4.14、§4.15、§4.25；AGENTS.md 目录归属表；`docs/coding_agents/`；`skills/teamup/SKILL.md`；`.claude/skills/verify-crew/`。
- 证据：`~/.crew/reports/opencode-adapter.md`：第 3 节 Linux 实测（「实测 #n」），第 8 节原生 Windows 实测（「W#n」）。2026-12-09，opencode 1.19.4；Linux 用 hc 0.1.21、独立 `HC_SESSION`；Windows 用 hc.exe 0.1.23、经 `scripts/lib/win-hc-session.sh` 认领的独立测试 core；模型一律用本地假 OpenAI 兼容服务（录请求体）。

## 1. 问题与约束

**现状**：crew 支持 pi、claude、codex（`src/staff/profile.rs` 的 `Agent`）。用户机器上有 opencode 1.19.4（npm 包 `opencode-ai`，bun 编译的原生可执行文件 `bin/opencode.exe`），要接成员工可用的 agent，原生 Windows 第一版一起支持（Q2）。

**谁受影响**：选 `agent = "opencode"` 的员工；Commander（派活、`hc wait`、revive）；网页招聘 / 员工页。pi / claude / codex 员工的行为与测试期望值**不变**。

**不能动的约束**：

1. `~/.config/opencode` 是用户配置，crew 只读（DESIGN 第 18 条同一原则）。
2. 只有 `src/agent/` 可以出现 opencode 的参数名、环境变量名与配置键名；这条要有能失败的检查（§4 的 `opencode_literals_only_in_agent`）。插件放新目录 `opencode-plugin/`（Q5）。
3. 模块层号（`src/arch_tests.rs:66-87`）：`agent` 第 2 层、`launch` 第 3 层、`infra` 第 0 层，只许往下依赖；起子进程的文件要在 `arch_tests::SPAWN_ALLOWED` 里。
4. 主 crate 不加异步运行时与新依赖；不读 SQLite。
5. 员工只经 MCP 写记忆（第 22 条）；固定 skill 追加、不屏蔽 agent 自己的（第 11 条）；协作图不读会话文件（第 20 条）。
6. 受管文件只经 `fsutil` 写；写进磁盘的系统提示先过凭据扫描（PLAN §3.6）。
7. 原生 Windows 上派活走 `hc connect` 的 `terminal.run`（PLAN §4.11 第 2 项），整条命令行受 30000 UTF-16 码元预算（§4.11 第 5 项）。
8. 生产代码里每个 `"CREW_…"` 字面量都要登记在 `hc::CREW_ENV_VARS`，登记一个就要给网页 shell 的三组包装命令各加一版（`src/hc/mod.rs:132-170`，只增不删）。

**实测得到、决定设计的事实**：

| # | 事实 | 依据 |
|---|---|---|
| F1 | 交互入口 `opencode [project]`（TUI，alternate screen）。参数：`-m provider/model`、`-c/--continue`、`-s/--session <id>`、`--fork`、`--prompt <文本>`、`--agent`、`--auto`、`--pure`、`--mini`。TUI 没有推理强度参数 | 实测 #1、#8 |
| F2 | 配置按序叠加：全局 → `OPENCODE_CONFIG` → 项目 → 各配置目录（全局目录、项目 `.opencode/`、`~/.opencode/`、`OPENCODE_CONFIG_DIR`）→ `OPENCODE_CONFIG_CONTENT`。深合并；`instructions` 取并集、`plugin` 拼接，其余数组整块替换 | 源码；实测 #3、#4 |
| F3 | `OPENCODE_CONFIG_DIR` 是追加的一个配置目录 | 源码；实测 #5 |
| F4 | `instructions` 文件以 `Instructions from: <路径>` 进 system 消息，用户的在前、crew 的在后；Windows 路径同样生效 | 实测 #12；W#4 |
| F5 | 内联 `skills.paths` 会替换用户 / 项目的同名字段；配置目录的 `skills/` 是追加，可以是软链（Linux）、junction 或复制（Windows） | 实测 #4、#5、#22；W#5 |
| F6 | 配置目录没有 `node_modules/` 时 opencode 往里 `npm install @opencode-ai/plugin`（64 MB、联网，Windows 上阻塞启动）。`Npm.install`：目录不可写 → 跳过；没有 `node_modules/` → 安装；否则只比**包名**。空 `node_modules/` + `package-lock.json`（`packages[""]` 依赖含 `@opencode-ai/plugin`）即跳过。opencode 还会写一个 `.gitignore` | 源码（评审复核）；实测 #6、#15、#23；W#2、W#7 |
| F7 | 配置目录的 `{plugin,plugins}/*.{ts,js}` 会被加载（**`.ts` 实测可用**）；插件拿到 `event` 回调与 SDK `client` | 源码 glob；实测 #11、#13、#17、#20、#26；W#3 |
| F8 | opencode 自己不发 OSC 7501，hc 不认识它 | 实测 #7、#8；W#1 |
| F9 | 插件写 7501 后 hc 给出 `status`、`hc ls` 的 `agent: opencode`、`hc wait` 按它返回。Linux 写 `/dev/tty`；Windows 写 `CONOUT$` 或 stdout 都行 | 实测 #11、#12、#17；W#3 |
| F10 | 会话 ID 不能预设（`Session not found`，exit 1）；形如 `ses_` + 26 位字母数字；首条消息提交时才建 | 实测 #9、#10、#13 |
| F11 | `opencode session list --format json [-n N] [--pure]`：只列**根会话**（源码 `list({roots: true, limit})`，评审复核），字段 `{id, title, updated, created, projectId, directory}`，按项目（git 根提交）列、同仓库所有 worktree 共用；**一个会话都没有时什么都不输出**（实测 #27）；`--pure` 可用（实测 #27）；Windows 上 `directory` 与 hc 的 `cwd` 逐字相同 | 源码；实测 #10、#27；W#6 |
| F12 | `--session <id>` 接回时 `--prompt` 不提交（2/2） | 实测 #14 |
| F13 | 插件调 `client.session.promptAsync`，消息进接回的会话；请求体带 `model: {providerID, modelID}` 时用这个模型、TUI 也跟着换（不带时用会话原来的模型） | 实测 #20、#24；SDK 的 `promptAsync` 参数还有 `agent`、`variant` |
| F14 | 新会话的首条消息 `--prompt` 启动即提交；`--prompt=<值>` 的值以 `--` 开头、带换行也原样进消息（Linux）；Windows 上经 `terminal.run` 带换行同样可用 | 实测 #12、#25；W#3 |
| F15 | 推理强度：配置的 variant 会被 `~/.local/state/opencode/model.json` 的持久选择压过 | 实测 #16 |
| F16 | MCP 深合并并存；工具名 `<服务器>_<工具>`（`crew_crew_mem_add` 等） | 实测 #4、#12 |
| F17 | 同名 skill：WARN 后保留先加载的 | 实测 #19 |
| F18 | `hc send` 20 行一次提交完整；权限请求 → `blocked`、`kind: permission` | 实测 #17、#18 |
| F19 | 本机设了 `OPENCODE_DISABLE_CLAUDE_CODE_SKILLS=1`；默认 opencode 还扫 `~/.claude/skills`、`~/.agents/skills`、全局配置目录的 `skill(s)/` | `env`；源码 |
| F20 | npm 全局安装：`%APPDATA%\npm\opencode.cmd` 是包装，postinstall 把平台二进制拷到 `node_modules\opencode-ai\bin\opencode.exe`；`--ignore-scripts` 安装时那个文件不是真正的 PE | `postinstall.mjs:28-29`；真实 Windows npm 安装未实测 |

## 2. 方案对比

### 2.1 系统提示、MCP、skill、状态插件怎么送进去

| 方案 | 做法 | 代价 | 风险 | 回滚 |
|---|---|---|---|---|
| 0 什么都不改 | 不支持 | 无 | 需求落空 | — |
| A（选定） | 每次上岗生成一个配置目录，`OPENCODE_CONFIG_DIR=<它>`：`opencode.json`、`system.md`、`skills/`、`plugins/crew.ts`、`crew.json`、安装桩 | 一个缓存目录（按实例） | 用户自设的 `OPENCODE_CONFIG_DIR` 被顶掉（Q4：拒绝）；安装桩依赖只比包名的实现（F6，失效自动报警，§3.7） | 删掉适配即可 |
| B | 全放 `OPENCODE_CONFIG_CONTENT`，skill 用 `skills.paths`，不要插件 | 零目录 | 替换用户的 `skills.paths`（F5）；顶掉用户的 `OPENCODE_CONFIG_CONTENT`；没有状态 | 易 |
| C | 插件写进用户的 `~/.config/opencode/plugins/`（Orca 默认做法） | 状态精确 | 违反约束 1 | — |
| D | `--agent crew-<员工>` + agent `prompt` | 真正的 agent 提示 | 替换 opencode 自带的 build 提示 | 易 |

**跳过 npm 安装用安装桩，不用只读目录**：只读在 NTFS 上要 ACL 才挡得住目录写入，两平台两套做法；安装桩在两平台都实测跳过（实测 #23；W#2、W#7）。

### 2.2 会话 ID 怎么拿（`crew revive`）

| 方案 | 做法 | 风险 |
|---|---|---|
| 0 不支持接回 | 一律 `no_session` | 重启后上下文全丢 |
| a（选定） | revive 时跑 `opencode session list`，按 §3.6 的规则挑：先认已知 ID，再按时间窗，退路有下限，同批一对一分配 | 同 cwd 同时起的两个员工各自首条消息都失败时仍可能分错；JSON 形状是 opencode 的接口 |
| b | 插件把 ID 交给 crew | 插件要写 crew 的数据或调 hc，违反约束 |
| c | 读 `opencode.db` | 加 SQLite 依赖 |

### 2.3 revive 的恢复说明怎么送进去

| 方案 | 结论 |
|---|---|
| `--session <id> --prompt=…` | 不行（F12） |
| crew 上岗后 `hc send` | 要等 TUI 输入框就绪，`run.rs` 要新增「启动后等待再发」 |
| **插件发（选定）** | `crew.json` 里带 `resume`，插件调一次 `promptAsync`，带上档案的模型与 `--agent`（F13），发前查重（§3.3） |

### 2.4 推理强度（Q1：拒绝）

variant 会被 opencode 自己存的选择压过（F15）；写了 `effort` 就报错。

### 2.5 原生 Windows（Q2：第一版一起支持）

| 问题 | 选定 | 放弃的 | 依据 |
|---|---|---|---|
| 插件往哪写 OSC | win32 打开 `CONOUT$`（opencode 自己在 win32 上用 `CONIN$` 代替 `/dev/tty`），打不开退到 fd 1 | 只写 stdout | W#3 |
| 跳过 npm 安装 | 安装桩（两平台同一套） | NTFS ACL | §2.1 |
| skill | Windows 上复制（`fsutil::copy_dir`，同 claude 插件目录） | junction（可用，W#5，但清理要认 reparse point）；软链要开发者模式 | W#5 |
| 启动 | `terminal.run`：argv 从 `opencode.exe` 绝对路径开始，`env` 带 `CREW_HOME`、`CREW_STAFF`、`OPENCODE_CONFIG_DIR` | — | W#3 |
| 命令行预算 | `--prompt=…` 归首条消息一段，超 30000 拒绝（同 codex） | 首条消息走插件：新会话没有 ID | 其余参数很短 |
| 二进制 | 先找 `opencode.exe`；只找到 npm 的 `opencode.cmd` 时，看同目录 `node_modules\opencode-ai\bin\opencode.exe`：是普通文件且前两个字节是 `MZ` 才用，否则按现有 `script_refused` 拒绝；`crew agents` 的 `path` 显示解析出的 exe | 一律拒绝 `.cmd` | F20；坏 exe 交给 hc 会弄坏 holder（评审 P2-6，hc 0.1.22） |
| cwd 比较 | 纯函数 `same_dir(a, b, os)`：windows 去 `\\?\`、`/`→`\`、去尾分隔符、不分大小写；其他平台逐字 | 只逐字 | W#6 |
| 首次启动卡住 | 不归 crew 管：用户全局配置目录没装过 `@opencode-ai/plugin` 时 opencode 先装完再起（本机约 3 分钟）；用户手册写「先自己跑一次 opencode」 | — | W#7 |

## 3. 选定方案

### 3.1 一次上岗的启动方式

Linux / macOS / WSL2：

```
hc run --bg --json --name <instance> --cwd <dir> \
  --label crew=1 --label crew.staff=<s> --label crew.project=<key> -- \
  /usr/bin/env PATH=<调用方 PATH> CREW_HOME=<abs> CREW_STAFF=<s> \
    OPENCODE_CONFIG_DIR=<CREW_HOME>/cache/opencode/<kind>-<instance>-<pid>-<unix_ms> \
  <opencode 绝对路径> [-m <model>] [--session <id>] <profile.args…> [--prompt=<首条消息>]
```

原生 Windows：`terminal.run`，`argv` = `[<opencode.exe>, -m, <model>, (--session, <id>), <profile.args…>, --prompt=<首条消息>]`，`env` = `{CREW_HOME, CREW_STAFF, OPENCODE_CONFIG_DIR}`，配置目录在 `%USERPROFILE%\.crew\cache\opencode\`。

- 派活带 `--prompt=<首条消息>`（`=` 写法；以 `--` 开头、带换行的值实测原样提交，F14）。前台 `crew run` 不带。
- revive：`--session <id>`，不带 `--prompt`；恢复说明由插件发（§3.3）。
- 不打 `crew.session` label（同 codex）；不传位置参数 `[project]`；不设别的 `OPENCODE_*`。

### 3.2 配置目录（每次上岗生成）

```
<CREW_HOME>/cache/opencode/<kind>-<instance>-<pid>-<unix_ms>/   create_private_dir_all（unix 0700）
  opencode.json      write_private_new（0600）：可能含额外 MCP 的 headers / environment 原文
  system.md          0600；写之前凭据扫描（promptfile::check_secrets），命中就不建目录、exit 1
  crew.json          0600；插件读：{"initial": "working"|"idle", "resume": {session, message, model?, agent?} | null}
  skills/<名字>      unix：软链；windows：复制。只放 opencode 自己扫不到的（§3.4）
  plugins/crew.ts    0600；内置插件（include_str!，opencode-plugin/src/crew.ts 原样）
  node_modules/      空目录 ┐ 安装桩（F6）
  package-lock.json        ┘ {"packages":{"":{"dependencies":{"@opencode-ai/plugin":"*"}}}}
```

opencode 运行时会在里面写 `.gitignore`，清理时一起删。

`opencode.json`（只来自 crew 的配置；serde_json 转义路径，Windows 反斜杠实测可用）：

```json
{
  "$schema": "https://opencode.ai/config.json",
  "instructions": ["<目录>/system.md"],
  "mcp": {
    "crew": {"type": "local", "command": ["<crew 绝对路径>", "mcp", "--staff", "<s>"],
             "environment": {"CREW_HOME": "<abs>"}, "enabled": true},
    "<额外 stdio>": {"type": "local", "command": ["<command>", "<args…>"], "environment": {…}, "enabled": true},
    "<额外 HTTP>":  {"type": "remote", "url": "<url>", "headers": {…}, "enabled": true}
  }
}
```

- 每个 MCP 显式 `enabled: true`；用户同名条目的其他字段会合并进来，文档写明。HTTP 形式未单独实测（D5）。
- **命名与清理**：沿用 `launch::promptfile` 的 `FileName`（`<kind>-<instance>-<pid>-<unix_ms>`）与 `stale` 规则（`hc`：实例名不在 `hc ls` 且 mtime 超过 10 分钟；`fg`：pid 不在；`dry`：1 小时）。promptfile 现在只认文件（`FileName::parse` 要 `.md`，`promptfile.rs:79`；`scan` 只列文件，`:203`；`cleanup` 用 `remove_file`，`:228`），改成：`FileName` 带后缀参数（`Some(".md")` / `None`），`scan` 带「列文件 / 列目录」参数，目录用 `fsutil::remove_dir_all` 删。删除**不跟随** `skills/` 里的软链（测试钉住，§7）。Windows 上删不掉（opencode 还开着文件）就跳过，下次再删。
- **生成顺序**：同级 `.tmp-<pid>` 里建好，再 rename；hc 启动失败（exit 3）时删掉本次目录。

### 3.3 插件 `crew.ts`

- 源码 `opencode-plugin/src/crew.ts`，只用可擦除的 TS 语法（node `--experimental-strip-types` 能直接跑、opencode 能直接加载，F7）；需要的 opencode 类型放 `opencode-plugin/src/opencode-shim.d.ts`（同 `pi-extension/src/pi-shim.d.ts`）。模块**只导出插件工厂一个函数**（加载器可能把每个导出都当插件调用，评审未核清，只导出一个就不用管）。
- **写终端**：模块加载时打开一次（win32 `CONOUT$`，其他 `/dev/tty`；win32 打不开退到 fd 1，其他打不开就什么都不写），之后每条 OSC 用**一次** `writeSync` 写完整条，格式同 pi：`ESC]7501;state=<s>:app=opencode[:kind=<k>][:msg=<base64>]ESC\`。tty 写入在一次 write 内整体加锁，OSC 只会落在 TUI 两次 write 之间。不联网、不写文件、不调 hc、不抛异常。
- **状态机**：

  | 输入 | 动作 |
  |---|---|
  | 加载 | 报 `crew.json` 的 `initial`：派活（有首条消息）与 revive 为 `working`，前台 `crew run` 为 `idle`。避免 hc 把「刚起、还没开始干活」的 idle 当成已停下（`hc wait` 立刻返回，评审 P2-2）。`working` 状态 60 s 内没有任何根会话的 `session.status` 时改报 `idle`（首条消息提交失败时不会一直挂着 working） |
  | `session.created` 且 `info.parentID` 非空 | 记为子会话，之后忽略它的 `session.status` 与 `session.idle` |
  | 根会话 `session.status` = `busy` / `retry` | 待处理数为 0 时报 `working`（`retry` 带 `msg` = 重试原因） |
  | 根会话 `session.status` = `idle` 或根会话 `session.idle` | 待处理数为 0 时报 `idle` |
  | `permission.asked` / `question.asked`（含子会话的） | 待处理数 +1，报 `blocked`（`kind=permission` / `question`） |
  | `permission.replied` / `question.replied` / `question.rejected` | 待处理数 −1（不低于 0）；归零时报 `working` |
  | 根会话 `session.error` | 报 `error` |

- **恢复**：`crew.json` 的 `resume` 非空时，加载 1 s 后：先 `client.session.messages` 看该会话最后一条用户消息，文本与 `resume.message` 相同就不发（员工在 bash 工具里嵌套跑 opencode 时会再加载一次插件，评审 P2-8）；否则 `client.session.promptAsync`，body 带 `parts`，有 `model` 时带 `model: {providerID, modelID}`（`profile.model` 按第一个 `/` 切开），有 `agent` 时带 `agent`（`profile.args` 里的 `--agent <x>` / `--agent=<x>`，由 `agent::opencode` 取）。失败只吞掉。
- **测试缝**：工厂读 `ctx.$crew`（测试注入 `{write, platform, readConfig, setTimeout}`），opencode 给的 `ctx` 没有这个键时用真实实现。

### 3.4 能力表与 `crew agents`

```
opencode	system_prompt=yes	fixed_skills=yes	runtime_changes=no	memory_tool=MCP (crew mcp)	found=…
```

- `note`：`the system prompt, crew mcp, extra MCP servers and fixed skills go into a config directory crew generates per launch (OPENCODE_CONFIG_DIR); a crew plugin in it reports status to hc; the session ID cannot be preset, so crew revive finds it with opencode session list; effort is not supported`。
- `presets_session = false`；会话 ID 形状按 agent：opencode `ses_[A-Za-z0-9]{26}`，其余 UUID。`session_from_argv(agent, argv)` 多一个 agent 参数，opencode 认 `--session ses_…`（现在 `session.rs:45` 只收 UUID）。
- `native_skill_dirs`：`~/.agents/skills`、`~/.config/opencode/skills`、`~/.config/opencode/skill`（写死在 home 下，不跟随 `XDG_CONFIG_HOME`）；不含 `~/.claude/skills`（F19；重复时 opencode 去重）。
- `env_override`：`CREW_OPENCODE`（登记进 `hc::CREW_ENV_VARS`，见 §4）；二进制名 `opencode`。
- `from_hc_agent("opencode")`：插件报过状态后 hc 报的就是 `opencode`。

### 3.5 拒绝与提示（`crew lint` 报、`crew dispatch` / `run` / `revive` exit 1、网页拒绝写入）

| 情况 | message / hint 要点 |
|---|---|
| `effort` 写了（Q1） | opencode 没有按会话的推理强度；hint：删掉 effort，在 opencode 里自己选 variant |
| `model` 不含 `/` | 要 `provider/model`；hint：`opencode models` |
| `args` 里有 opencode 专属禁用参数：`--prompt`、`-s`、`-c`、`--fork`、`--pure` | 单独一张表 `OPENCODE_ONLY_ARGS`（不进全局 `FORBIDDEN_ARGS`：`-c` 在 codex 上合法，且 `src/hc/mod.rs:188` 有 `/bin/sh -c`，进了全局表参数名检查当场失败） |
| crew 自己的环境里有 `OPENCODE_CONFIG_DIR`（Q4） | 会被顶掉；hint：内容挪进 `~/.config/opencode`，或换 agent |
| 原生 Windows 上命令行超预算 | 同 codex 的文案，按段报大小 |
| 原生 Windows 上只找到 `opencode.cmd` 且旁边没有有效的 exe | `script_refused`，hint 指向 `CREW_OPENCODE` |

只警告、不拒绝（`crew lint` 报，上岗时 stderr 一行）：crew 自己环境里有 `OPENCODE_PURE`（插件不加载，没有状态）；`OPENCODE_CONFIG_CONTENT` 里有 `mcp.crew`（优先级最高，会盖掉 crew 的）；安装桩失效（§3.7）。

### 3.6 状态、协作图、revive

- 状态全部来自插件的 OSC 7501；hc、crew 都不改状态逻辑。协作图不读会话文件。
- **revive 怎么挑会话**（`agent::opencode::pick_sessions`，纯函数；子进程只在 `binary.rs`）：
  1. 取会话列表：在原 cwd 下跑 `opencode session list --pure --format json -n 100`，10 s 超时，stdout 边跑边读（不照搬 `probe_version` 的「try_wait 轮询 + 管道」，超过 64 KiB 会卡到超时）；**空输出当 `[]`**（F11）。环境用 crew 自己的；hc core 的 `XDG_DATA_HOME` 与 crew 的不同时会找不到会话（已知限制，§5）。`-n 100` 的名额由同仓库所有 worktree 共用（F11）。
  2. **已知 ID 优先**：label 或 argv（`session_from_argv(opencode, …)`）里有 `ses_` 形状的 ID，且在列表里 → `Resume(id)`（不看目录与时间：第二次 revive 时新终端的 `created_ms` 比会话晚，按时间窗会落空，评审 P1-1）。不在列表里 → 按下面找。
  3. **时间窗**：`directory` 与原 cwd 相同（`same_dir`）且 `created ∈ [created_ms − 5 s, created_ms + 10 min]`，取最早的。
  4. **退路（有下限）**：同目录、`created ≥ created_ms − 5 s` 的最新一个（不设上限，覆盖「10 分钟后才 `/new`」）；`resume: "last"`。没有就 `no_session`（不取终端创建之前的会话，评审 P1-2）。
  5. **同批一对一**：`revive --all` 一次接回同 cwd 的多个 opencode 实例时，按终端 `created_ms` 从早到晚依次挑，已分出去的会话不再给后面的实例。
- **语义**：退路接回仍是 `Session::Resume(id)`（argv 一律 `--session <id>`），`revive::Entry` 加 `fallback: bool`，`--json` 的 `resume` 在 `fallback` 时输出 `"last"`。`revive.rs:508-513` 写死 codex 的提示文字按 agent 分开：codex 仍是「`codex resume --last`」那句，opencode 写「picked the newest opencode session started in <cwd> after the terminal; check with hc read」。
- 会话不存在 / `session list` 失败 / 超时：`no_session`，stderr 带 opencode 的 stderr 第一行。

### 3.7 安装桩失效的报警

上岗前清理过期目录时（§3.2），顺带看**在岗**实例的目录：出现 `package.json`，或 `node_modules/` 不为空 → stderr 警告「opencode 改了安装规则，安装桩失效；缓存目录可能每次多出几十 MB，Windows 上启动会卡住」，hint 指向 `crew lint` 与本 ADR。`crew lint` 也报同一条（读 `<CREW_HOME>/cache/opencode/`）。理由：桩失效时 Windows 上每次派活都往新目录装约 64 MB，2026-12-02 已有 C: 写满的事故。

## 4. 模块边界与依赖方向

```mermaid
flowchart LR
  run[launch::run / revive] --> ocd[launch::opencode_dir]
  run --> agent[agent::launch]
  ocd --> pf[launch::promptfile]
  ocd --> ocp[agent::opencode 纯函数]
  agent --> ocp
  ocd --> fsutil[infra::fsutil]
  revive[launch::revive] --> ocp
  ocp --> bin[agent::binary 起子进程]
```

- `src/agent/opencode.rs`（第 2 层，**只放纯函数与常量**）：`launch`（argv / env）、`config_json(ctx)`、`crew_json(…)`、`PLUGIN_SOURCE`（`include_str!("../../opencode-plugin/src/crew.ts")`）、`INSTALL_STUB_LOCK`、`parse_session_list`、`pick_sessions`、`same_dir(a, b, os)`、`agent_arg(profile.args)`（取 `--agent`）、`OPENCODE_ONLY_ARGS`。opencode 的参数名、环境变量名、配置键名只出现在 `src/agent/`。
- `src/agent/binary.rs`（已在 `SPAWN_ALLOWED`）：新增 `run_capture(program, args, cwd, timeout) -> Result<Vec<u8>>`（边跑边读 stdout / stderr，超时就 kill）与 `npm_native_exe(cmd_path)`（Windows 上解析 npm 包装，查 `MZ`）。
- `src/launch/opencode_dir.rs`（第 3 层，新文件）：建目录、写文件（`fsutil::create_private_dir_all`、`write_private_new`）、凭据扫描（`promptfile::check_secrets`）、软链 / 复制 skill、清理与安装桩报警；返回路径给 `Ctx.opencode_dir`，由 `run.rs` 填（同 `claude_plugin_dir` 的模式）。
- `src/launch/promptfile.rs`：`FileName` 带后缀参数、`scan` 能列目录、目录用 `remove_dir_all` 删；Windows 提示文件的行为不变。
- `launch::cmdline` / `agent::reserved::arg_parts`：`--prompt=…` 归 `FirstMessage`；opencode 在原生 Windows 上过预算检查。
- `reserved.rs`：`agent_forbidden_arg(agent, arg)` 先查全局表，opencode 再查 `OPENCODE_ONLY_ARGS`（dsh 草案要同一个函数，谁先合并谁加）。
- `hc::CREW_ENV_VARS` 加 `CREW_OPENCODE`；`UNIX_PLAIN_WRAPPERS`、`UNIX_INTEGRATED_WRAPPERS`、`POWERSHELL_COMMANDS` 各追加一版（多 unset 一个 `CREW_OPENCODE`），`hc::tests::latest_wrappers_unset_every_crew_env_var` 管住；与 dsh 的 `CREW_DSH` 约定：后合并的分支 rebase 后在先合并的那版之后再加一版，不复用版本号。测试沙箱 `tests/common` 的环境变量白名单加 `CREW_OPENCODE`、`FAKE_AGENT_SESSION_LIST`。
- `src/arch_tests.rs`：新检查 `opencode_literals_only_in_agent`——字面量 `"OPENCODE_` 开头的、`"--prompt"`、`"--pure"`、`"--fork"` 只许出现在 `src/agent/`（写法同 `only_hc_module_reads_crew_hc`，`arch_tests.rs:430`），带反例测试；前端测试目录表（`:1289`）加 `opencode-plugin`，连同它的反例测试。
- 新目录 `opencode-plugin/`：`src/crew.ts`、`src/opencode-shim.d.ts`、`src/crew.test.ts`。`Makefile` 的 `web-test` glob 加 `'opencode-plugin/src/**/*.test.ts'`；`tsconfig.json` 的 `include` 加 `opencode-plugin/src`。
- 不新增 trait；不加依赖。

## 5. 失败模式

| 情况 | 行为 |
|---|---|
| opencode 改了配置目录、插件或 `Npm.install` 的行为 | 没有状态 / crew 工具，或安装桩失效：§3.7 自动报警；升级后先跑 D5 端到端 |
| 插件的 OSC 插进 TUI 一帧的中间 | 一次 `writeSync` 写整条、fd 只开一次（§3.3）；长会话后 `hc read` 检查（D5） |
| 首条消息没提交成功 | 插件 60 s 内没收到根会话状态就改报 `idle`，`hc wait` 不会挂死 |
| 免费额度用完 / 限流 | `working` + `msg`；文档写明看 `status.msg` |
| `session list` 失败、超时、JSON 形状变了 | `no_session`，stderr 带 opencode 的 stderr 第一行；空输出不算失败（= 没有会话） |
| hc core 的 `XDG_DATA_HOME` 与 crew 的不同 | crew 的 `session list` 看不到员工的会话 → `no_session`；文档写明（`OPENCODE_DB` 同理） |
| 同 cwd 同时起的两个员工首条消息都失败、之后各自 `/new` | 退路按时间先后一对一分配，仍可能交叉；接回后 `hc read` 确认 |
| 插件发恢复说明失败 | 会话照常在，没收到说明；Commander 手动 `hc send` |
| 员工在 bash 工具里再跑 opencode | 子进程继承 `OPENCODE_CONFIG_DIR`、再加载插件：发恢复说明前查重（§3.3），不会重复发；unix 上子进程大多没有控制终端，写不了 OSC |
| 用户只在 hc core 环境里设了 `OPENCODE_CONFIG_DIR` | crew 看不到，Linux 的 env 包装（Windows 的 `terminal.run` env）会静默覆盖它；Q4 的拒绝只看得到 crew 自己的环境；文档写明 |
| `OPENCODE_PURE=1` / `OPENCODE_CONFIG_CONTENT` 里有 `mcp.crew` | 前者插件不加载（没有状态），后者盖掉 crew 的 MCP；crew 环境里看得到时警告（§3.5） |
| 用户配置里也有 `mcp.crew` / 同名额外 MCP | crew 的字段覆盖、`enabled: true`，其他字段合并进来；文档写明 |
| 员工写报告到 cwd 之外 | `external_directory` 询问 → `blocked`；crew 不放行（Q3），文档写明 `--auto` 与 opencode 配置的写法 |
| opencode 写用户的状态 / 数据目录 | 与用户自己用 opencode 一样，crew 不清理；文档写明 |
| 用户全局配置目录没装过 `@opencode-ai/plugin` | opencode 启动时先装（Windows 本机约 3 分钟）；`session list --pure` 能否跳过这次安装未实测（D5） |
| Windows 上清理时 opencode 还开着文件 | 跳过，下次再删 |
| Windows 上 skill 是复制的 | 会话期间改原 skill 不同步；文档写明 |

## 6. 迁移与回滚

| 步 | 内容 | 可观测 | 回退 |
|---|---|---|---|
| D0 | 按附录改 DESIGN / PLAN / AGENTS.md；teamup `SKILL.md`（升 `version`）、verify-crew `references/features/hire.md`、`docs/coding_agents/README.md` 总览 | `make check` | revert |
| D1 | `Agent::Opencode`、`CREW_OPENCODE`（`CREW_ENV_VARS` + 三组包装命令新版本 + 沙箱白名单）、`crew agents`、`hire --agent opencode`、`/api/meta.agents`；上岗先一律拒绝；`opencode_literals_only_in_agent` | 能力表测试、`--json` 结构、`hc::tests::latest_wrappers_unset_every_crew_env_var` | revert |
| D2 | `promptfile` 能管目录、`launch::opencode_dir`、argv、`terminal.run`、拒绝与警告、清理、安装桩报警、dry-run、预算、`binary::run_capture` / `npm_native_exe` | §7 的 D2 各条；`make win-clippy` | revert；手动删 `~/.crew/cache/opencode` |
| D3 | 插件 `crew.ts` 与测试，接进 Makefile、tsconfig、arch_tests | `make web-test`、`cargo test arch_tests` | revert |
| D4 | revive：`pick_sessions`、`session_from_argv` 带 agent、`fallback` 字段、按 agent 的提示 | `tests/cli_revive.rs` 与单测 | revert |
| D5 | 网页（`api/types.ts:6`、`App.tsx:1147`、`StaffPage.tsx:181` 的默认列表、`widgets/effort.ts` 注释、`StaffForm.tsx:75-86` 选 opencode 时禁用并清空推理强度；`agentIcon.ts` 对 opencode 返回 null，即不加图标）、PLAN §4.14 的类型表、`docs/coding_agents/opencode.md`、Linux 与原生 Windows 端到端 | `make web-test`；§7 的端到端清单 | revert |

没有数据迁移：`profile.toml` 只多一个 `agent` 取值。不升 `API_LEVEL`：`/api/meta.agents` 多一项是追加。

## 7. 验证方式（每个关键决定对一条）

测试名是**尚未实现**的短名（实现时改成完整写法，让 `arch_tests::plan_test_names_exist_in_code` 生效；插件测试是 `.test.ts`，D3 把 `opencode-plugin` 接进前端测试目录表后同样受检）。按 `os` 分支的判断都写成带 `os` 参数的纯函数，在 Linux 的 `cargo test` 里覆盖 windows 分支。

| 决定 | 验证 |
|---|---|
| 层号与字面量 | `cargo test arch_tests`（`modules_depend_downward_only` 不放宽）；`opencode_literals_only_in_agent` 与它的反例测试 |
| 完整 argv（派活 / 前台 / revive） | `opencode_dispatch_argv_full`、`opencode_foreground_has_no_prompt`、`opencode_revive_uses_session_without_prompt` |
| 原生 Windows 的 `terminal.run` | `opencode_windows_run_request` |
| 命令行预算 | `opencode_windows_budget_counts_prompt` |
| 配置目录内容与权限 | `opencode_config_dir_contents`（`opencode.json`、`system.md`、`crew.json`、`plugins/crew.ts` 与 `include_str!` 一致、安装桩两项逐字）、`opencode_config_dir_files_are_private`（unix 0600 / 0700） |
| 目录的命名与清理 | `promptfile_dir_names_parse_without_suffix`、`opencode_stale_dirs_removed_by_promptfile_rules`、`opencode_dir_removed_when_hc_fails`、`opencode_cleanup_does_not_follow_skill_links`（软链目标里的文件还在）、`opencode_cleanup_skips_dirs_it_cannot_remove` |
| 安装桩报警 | `opencode_stub_broken_warns`（在岗目录里放 `package.json`） |
| skill 落地 | `opencode_skills_link_on_unix_copy_on_windows`、`opencode_native_skill_dirs_skip` |
| 凭据命中不写 | `opencode_secret_in_prompt_writes_nothing` |
| 拒绝与警告 | `opencode_effort_refused`、`opencode_model_without_slash_refused`、`opencode_only_args_refused_but_c_allowed_for_codex`、`opencode_user_config_dir_env_refused`、`opencode_pure_env_warns` |
| npm 包装 | `opencode_npm_shim_resolves_native_exe`、`opencode_npm_shim_without_pe_header_is_refused` |
| 子进程 | `run_capture_reads_large_output_without_deadlock`（> 64 KiB）、`run_capture_times_out` |
| revive | `revive_opencode_finds_session_in_window`、`revive_opencode_twice_keeps_argv_session`、`revive_opencode_fallback_ignores_sessions_before_the_terminal`、`revive_opencode_batch_assigns_distinct_sessions`、`revive_opencode_no_sessions_is_no_session`（假 agent 的 `session list` **空输出**）、`revive_opencode_json_reports_last_on_fallback`、`revive_hint_names_the_agent`（假 agent：argv 为 `session list --pure --format json -n 100` 时输出 `$FAKE_AGENT_SESSION_LIST` 的内容，变量不存在时空输出） |
| 恢复说明带模型与 agent | `opencode_crew_json_carries_model_and_agent`；插件测试 `resume sends model and agent` |
| cwd 比较、会话 ID 形状 | `same_dir_windows_ignores_case_separators_and_verbatim_prefix`、`same_dir_unix_is_exact`、`session_id_shapes_per_agent`、`session_from_argv_reads_opencode_session` |
| 插件（`crew.test.ts`，`make web-test`） | `starts working when crew.json says so`、`falls back to idle without root status`、`busy then idle reports working then idle`、`child session status and idle are ignored`、`child session idle while root busy stays working`、`two pending permissions stay blocked until both replied`、`retry carries the message`、`resume sends model and agent`、`resume is skipped when the last user message matches`、`each OSC is one write on one fd`、`win32 writes to CONOUT$ and falls back to stdout`、`no tty on unix writes nothing` |
| 网页 | `StaffForm` 选 opencode 时推理强度禁用并清空（D5 加测试名） |
| 端到端（D5，手动，隔离环境，假模型） | Linux：复跑报告 §3 的 #11–#20、#23–#26，外加两个假 provider 的恢复说明（#24）、`--pure` 跳过全局目录安装。原生 Windows：新脚本 `scripts/win-opencode-e2e.sh`（套 `scripts/lib/win-hc-session.sh`，opencode.exe 由 `OPENCODE_EXE` 指定，不进 `cargo test`），见下表。真实模型各一次「回复 ok」 |

**原生 Windows 端到端清单**：

| # | 步骤 | 断言 |
|---|---|---|
| 1 | `crew.exe dispatch <opencode 员工>`（`CREW_OPENCODE=<opencode.exe>`） | `hc get`：argv 从 opencode.exe 开始，`env` 有 `OPENCODE_CONFIG_DIR`；`status.app == "opencode"`、起步即 `working`（W#3 手工通过，未经 crew） |
| 2 | 首条消息多行 | 假模型收到的 user 消息与任务全文逐字相同（W#3） |
| 3 | 系统提示与 skill（复制） | 请求体 system 含 `Instructions from: C:\…\system.md` 与 skill 名（W#4、W#5） |
| 4 | `crew mcp` | 请求体 tools 含 `crew_crew_mem_add` |
| 5 | 安装桩 | 跑完后配置目录里没有 `package.json`（W#2） |
| 6 | 权限请求 | `TOOLTEST` → `blocked`、`kind == "permission"`；拒绝后回 `working` / `idle` |
| 7 | revive | kill 后 `crew.exe revive --all`：argv 有 `--session ses_…`、屏上有恢复说明、请求体 `model` 是档案的模型（两个假 provider） |
| 8 | 二次 revive | 再 kill、再 revive：接的仍是同一个会话 |
| 9 | 清理 | 再派一次：过期目录被删、在岗实例的目录保留；opencode 还开着的目录跳过不报错 |
| 10 | 超预算 | 30 KB 的任务文件 → exit 1、按段报 |
| 11 | npm 安装形状 | 真 `npm i -g opencode-ai` 后 crew 从 `opencode.cmd` 找到原生 exe；`--ignore-scripts` 装的被拒绝（**要用户同意在 Windows 上全局安装**） |

## 8. 实施计划（每步可独立验收）

| 步 | 内容 | 验收 | 估算 |
|---|---|---|---|
| D0 | 文档（含 teamup、verify-crew、coding_agents 总览） | `make check` | 0.5 天 |
| D1 | 枚举、能力表、`CREW_OPENCODE` 三组包装命令与白名单、字面量检查 | 能力表测试、`--json` 结构、包装命令测试、arch_tests | 0.75 天 |
| D2 | promptfile 管目录、`launch::opencode_dir`、argv、`terminal.run`、拒绝与警告、清理、安装桩报警、预算、`run_capture`、npm 包装 | §7 的 D2 各条；`make win-clippy` | 2.5 天 |
| D3 | 插件 TS 化与状态机、接进 Makefile / tsconfig / arch_tests | `make web-test`；`cargo test arch_tests` | 1.25 天 |
| D4 | revive 挑会话（已知 ID、时间窗、退路下限、一对一）、`fallback`、按 agent 的提示 | `tests/cli_revive.rs` 与单测 | 1 天 |
| D5 | 网页与表单、PLAN §4.14、用户手册、Linux 与原生 Windows 端到端 | 端到端清单 | 2 天 |

合计约 8 人日（估算；按评审重估：初稿 5，加原生 Windows 6.5，评审补 P0/P1 各项后 8；收进来的 P2 摊在 D2–D5 里）。D1 → D2 → D4 有先后；D3 可与 D2 并行。

## 9. 决定（2026-12-09）

| # | 问题 | 决定 | 谁定 |
|---|---|---|---|
| Q1 | opencode 员工写了 `effort` | 拒绝：写了就报错 | 用户 |
| Q2 | 原生 Windows | 第一版一起支持（§2.5、§7 清单） | 用户 |
| Q3 | crew 替员工放行 opencode 权限 | 不放行；文档写明 `--auto` 与 opencode 配置的写法 | 用户 |
| Q4 | 用户自设 `OPENCODE_CONFIG_DIR` | 第一版拒绝并给 hint（只看得到 crew 自己的环境，§5） | Commander |
| Q5 | 插件源码位置 | `opencode-plugin/`（TS，接进 `make web-test`、`tsconfig.json`、arch_tests 前端目录表） | Commander |

不阻塞实施、执行前要问用户：Windows 端到端第 11 条要在用户的 Windows 上全局装一次 `opencode-ai`。

## 附录 A：DESIGN 修改稿（D0 落进 DESIGN）

- 第 7 条：`agent = "pi" | "claude" | "codex"` → `agent = "pi" | "claude" | "codex" | "opencode"`；句末加「opencode 也是尽力兼容（ADR 0008）」。
- 第 16 条末尾加：「opencode 在四个平台都支持；原生 Windows 上的差异（插件写 `CONOUT$`、skill 复制、命令行预算、npm 包装解析）见 ADR 0008 §2.5。」
- 第 27 条末尾加：「opencode 不支持 `effort`：TUI 没有按会话的推理强度，配置里的 variant 会被 opencode 自己存的选择压过（ADR 0008 F15）；写了就报错（用户 2026-12-09 决定）。」
- 「启动适配」表加一列 opencode：

| 能力 | opencode |
|---|---|
| 档案 + 记忆进系统提示 | crew 生成的配置目录（`OPENCODE_CONFIG_DIR`）里 `opencode.json` 的 `instructions` 指向同目录的 `system.md`（进 system 消息，排在用户自己的 instructions 之后；所有平台都是文件） |
| 推理强度 `effort` | 不支持，写了就报错 |
| 固定 skill（追加） | 同一目录的 `skills/<名字>`（unix 软链，Windows 复制） |
| 运行中改提示 / 工具 | 不支持 |
| 记忆工具 | `crew mcp`，写在同一 `opencode.json` 的 `mcp.crew` |
| 额外 MCP（追加） | 并入同一 `opencode.json` 的 `mcp` |

- 表后加一句：「opencode 不自己报状态；crew 在同一目录放一个插件，经 OSC 7501 向 hc 报 idle / working / blocked / error（Linux 写 `/dev/tty`，原生 Windows 写 `CONOUT$`），revive 时由它发恢复说明。crew 不替 opencode 员工放行权限（用户 2026-12-09 决定）。」

## 附录 B：PLAN 修改稿（D0 落进 PLAN）

- §3.4 适配层参数表加一列 opencode：系统提示「`OPENCODE_CONFIG_DIR=<目录>`（unix 在 env 包装里，原生 Windows 在 `terminal.run` 的 `env` 里），见 §4.38」；模型「`-m <provider/model>`」；推理强度「拒绝」；固定 skill「目录里的 `skills/`，只放 opencode 发现不了的」；必加「`OPENCODE_CONFIG_DIR`」；记忆 MCP / 额外 MCP「目录里的 `opencode.json`」；首条消息「`--prompt=<msg>`」；会话「不预设；恢复：`--session <id>`，恢复说明由插件发（§4.38）」。启动 argv 代码块的 env 包装里 `[PI_PROGRAM_STATUS=1]` 后加 `[OPENCODE_CONFIG_DIR=<目录>]`。`profile.args` 黑名单一段加「opencode 另禁 `--prompt`、`-s`、`-c`、`--fork`、`--pure`（单独的表，只对 opencode）」。`CREW_PI` / `CREW_CLAUDE` / `CREW_CODEX` 的列举加 `CREW_OPENCODE`。
- §3.5「适配」一句加：「opencode 写进 §4.38 配置目录的 `opencode.json`（0600）：stdio 为 `{"type":"local","command":[command, …args],"environment":env,"enabled":true}`，HTTP 为 `{"type":"remote","url","headers","enabled":true}`；`exposure`、`toolExposure` 不读。」
- §3.6 开头加：「opencode 在所有平台都把系统提示写成文件，放在 §4.38 的配置目录里（`<CREW_HOME>/cache/opencode/`），命名、凭据扫描与清理规则同本节，对象是目录：`FileName` 带后缀参数、`scan` 能列目录、目录用 `fsutil::remove_dir_all` 删、不跟随软链。」
- §4.11 第 5 项（命令行预算）：适用对象从「codex」改成「codex 与 opencode」；opencode 的 `--prompt=…` 归首条消息一段。
- §4.14：web 的 `AgentName` 加 `"opencode"`；员工表单选 opencode 时推理强度禁用并清空。
- §4.15 表加一行：opencode｜不能预设，不加参数、不打 label｜revive 时在原 cwd 下跑 `opencode session list --pure --format json -n 100`（空输出 = 没有会话；同仓库所有 worktree 共用 100 条名额）：label / argv 里已有的 `ses_` ID 在列表里就用它；否则取 `directory` 与原 cwd 相同（原生 Windows 上不分大小写、不分 `/` 与 `\`）、`created ∈ [created_ms − 5 s, created_ms + 10 min]` 的最早一个；再没有就取同目录 `created ≥ created_ms − 5 s` 的最新一个（`resume: "last"`）；`--all` 时同 cwd 的实例按创建先后一对一分配｜`--session <id>`，恢复说明由插件发（§4.38）。`profile.args` 禁止的会话参数加 opencode 的 `-s`、`-c`、`--fork`。「已知限制」加：crew 与 hc core 的 `XDG_DATA_HOME` / `OPENCODE_DB` 不同时找不到会话。`resume` 字段说明加「opencode 的退路也是 `"last"`，argv 仍是 `--session <id>`」。
- §4.25 档位核对表加一行：opencode｜1.19.4｜TUI 无参数，配置 `agent.<名字>.variant` 被 `~/.local/state/opencode/model.json` 的持久选择压过（ADR 0008 F15）｜—｜拒绝（用户 2026-12-09）。正文「三家都接受五档」后加「opencode 不接受 effort，`agent::effort_conflict` 对 opencode 只要写了就报」。
- 新增 §4.38 OC：接入 opencode——内容为本 ADR §3、§5、§7 的契约部分（含原生 Windows 端到端清单），验收测试名照 §7（实现前写短名）。

## 附录 C：AGENTS.md 修改稿（D0 落进 AGENTS.md）

目录归属表加一行：

| 路径 | 内容 | 规则 |
|---|---|---|
| `opencode-plugin/` | crew 生成的 opencode 配置目录里的插件（ADR 0008）：根会话状态 → OSC 7501，revive 时发恢复说明 | TS（只用可擦除语法），模块只导出插件工厂；只写自己的控制终端（unix `/dev/tty`，win32 `CONOUT$`，退路 stdout）、只调 opencode 给的 `client`；不联网、不写文件、不调 hc、不读写 `~/.crew`；主 crate 用 `include_str!` 嵌入；`src/*.test.ts` 在 `make web-test` 里跑，`tsconfig.json` 的 `include` 含 `opencode-plugin/src`，`src/opencode-shim.d.ts` 只放用到的 opencode 类型 |

`src/agent/` 一行改成「只有这里可以出现 pi、claude、codex、opencode 的参数名，以及 `OPENCODE_*` 环境变量名（`arch_tests::opencode_literals_only_in_agent`）」。「格式与静态检查」一节 `make web-test` 的说明加 `opencode-plugin/src`。
