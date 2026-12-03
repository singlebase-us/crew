# crew-rs 第一版待定问题

DESIGN 没定、但实现时必须定的点。每条包括：问题、可选方案、推荐方案和理由、影响哪个阶段。PLAN 按推荐方案写；用户改了决定，就回头改 PLAN 的对应小节。

能直接回答“全部按推荐”；有不同意见时，只写出要改的那几条编号。

## 总表

| # | 问题 | 推荐 | 阶段 |
|---|---|---|---|
| Q1 | project-key 规范化、worktree 归属 | 用主仓库根，worktree 共享 key；交接文件头部校验路径（2026-11-27 起不做交接） | P1–P3 |
| Q2 | 成员规程放哪（DESIGN 缺口） | 内置默认，`~/.crew/protocol.md` 可覆盖 | P3 |
| Q3 | 系统提示结构与长度上限 | 分段上限，总计 24000 字；超限拒绝启动，不截断 | P3 |
| Q4 | 首条消息格式 | `任务文件：<路径>` + 全文；超过 16000 字只发路径 | P3 |
| Q5 | 记忆额度 | ~~单条 300 字，总量 6000 字，最多 40 条~~ → 2026-11-26 改为：最多 80 条；标题 60 字；正文有标题 800 字、无标题 300 字；注入成本合计 6000；超限拒绝 | P1、P4；MI1–MI2 |
| Q6 | memory.toml 空值写法（DESIGN 示例类型不一致） | 没有值就省略，读取时兼容 `""` | P1 |
| Q7 | pinned 与人 / 员工的区分 | 有 `CREW_STAFF` 环境变量即员工模式 | P4、P5 |
| Q8 | `model` 怎样翻译 | 原样传递，只换参数名；思考强度写进 args | P3 |
| Q9 | 权限 / 沙箱参数放哪 | 写进 `args`，不新增字段 | P2、P3 |
| Q10 | skill 搜索路径、私有 skill | 私有目录 → `config.toml` 的 `skill_paths`；私有 skill 自动加载 | P1、P3 |
| Q11 | pi 怎样拿到记忆工具 | 第一版走 CLI，不改用户的 pi 配置 | P3、P5 |
| Q12 | MCP 工具清单 | 最小集加 undo、log，只作用于自己；2026-11-26 起另有 search、get，共 10 个 | P5；MI2 |
| Q13 | hc run 包装方式、label、生命周期 | 沿用 `env` 包装（hc 不跟踪首条消息，T3.5 顺带实测替代方案）；跟随父终端 | P3 |
| Q14 | teamup 员工迁移 | 第一版之后做 `crew import-teamup` | P6 |

## 项目与数据格式

### Q1 project-key 的规范化，以及 worktree 归属

- **问题**：DESIGN 规定 key 是“git 仓库根路径的规范化形式”，但没说两件事：一是 worktree 的根和主仓库根不同，按字面理解，各 worktree 的交接互不相通（teamup 为此专门加了 `--project`）；二是规范化规则本身，`/a/b-c` 和 `/a-b/c` 都会变成 `a-b-c`，会撞 key。记忆的 `project` 字段和 profile 的 `projects` 是否把 worktree 算作同一个项目，也没说。
- **方案**：
  - A. 用 `--show-toplevel`（当前 worktree 的根）。每个 worktree 是独立项目。
  - B. 用 `--git-common-dir` 的上一级（主仓库根）。所有 worktree 共享 key、交接和项目记忆。
  - C. 每次 `crew run` 用 `--project` 手工指定（teamup 的做法）。
- **推荐 B**。worktree 在团队里只是同一项目的并行工位，交接本来就应该连续。C 需要人记住传参，teamup 已经证明这样容易漏。规范化规则：去掉开头的 `/`，每个路径分量里 `[A-Za-z0-9._]` 以外的字符换成 `_`，分量之间用 `-` 连接，不改大小写（Linux 路径区分大小写）。为防止撞 key，交接文件第一行写入原始绝对路径，读取时校验，不一致就拒绝注入。不在 git 仓库里时用 cwd，并在 stderr 警告。记忆 `project` 的匹配同时检查 cwd 和主仓库根，命中任一个就注入，这样只写主仓库路径的条目在 worktree 里也会生效。
- **影响**：P1（T1.3、T1.5）、P2（T2.2）、P3。
- **2026-11-27**：不做交接（DESIGN 第 23 条），交接文件和它的头部校验都没有了；worktree 共享 key 的推荐不变（hc label `crew.project`、记忆的 `project` 仍按它算）。

### Q6 memory.toml 里“空值”的写法

- **问题**：DESIGN 示例中 `created = 2026-11-20` 是 TOML 日期，`until = ""` 却是字符串。同一个字段有值时是日期、没值时是字符串，类型不一致；`project = ""` 也是同样的问题。
- **方案**：A. 照写 `""`，读取时兼容两种类型；B. 可选字段没有值就省略不写，有值才写，`until` 有值时用 TOML 日期。
- **推荐 B**。类型唯一，serde 直接映射为 `Option<NaiveDate>` / `Option<String>`，lint 规则也简单。为兼容手写文件，读取时把 `""` 也当作“无”，但 crew 写出时一律省略。
- **影响**：P1（T1.5）、P4。

### Q9 权限 / 沙箱参数放在哪

- **问题**：现有 teamup 员工都依赖权限参数：claude 用 `--dangerously-skip-permissions`，codex 用 `-s workspace-write -a never --add-dir …`。新的 profile 没有对应字段，只有 DESIGN 说“尽量不用”的 `args`。
- **方案**：A. 写进 `args`，原样传递；B. 新增字段 `sandbox = "none" | "workspace" | "read-only"`，由适配层翻译；C. 全局 config 按 agent 设默认参数。
- **推荐 A**（第一版）。每个员工只绑定一种 agent，原样写参数不存在跨 agent 的歧义。B 的翻译有损（claude 没有真正的文件沙箱，翻译出来会让人误以为有），违反 DESIGN 第 9 条“实话实说”。第一版不支持占位符（DESIGN 第 10 条之后，不再需要 `{runs_dir}`）。`crew agents` 给出每种 agent 推荐的权限参数，lint 对适配层控制的参数报错（PLAN §3.4）。如果以后大多数员工都要写同样的 args，再考虑 C。
- **影响**：P2（T2.1 hire 要支持 `--arg`）、P3。

### Q10 skill 的搜索路径；claude 的固定 skill

- **问题**：DESIGN 说 skill 名“在 skill 搜索路径里找”，但没定义这个路径；也没说员工私有的 `skills/<skill>/` 是否不用列在 `skills` 里就自动加载。此外，claude 没有 `--no-skills`，`--plugin-dir` 只能**追加** skill，没法屏蔽用户级的 `~/.claude/skills`。
- **方案**：
  - 路径：A. 固定顺序：员工私有 `skills/` → `~/.agents/skills` → `~/.claude/skills` → `~/.pi/agent/skills`；B. 员工私有 `skills/` → `config.toml` 的 `skill_paths`（默认值等于 A 的后三项）。
  - 私有 skill：C. 自动加载；D. 必须在 `skills` 中列出才加载。
- **推荐 B + C**。B 让路径可配置，又不需要每台机器都写配置。C 是因为私有 skill 本来就是员工自己的东西，再列一遍是重复，lint 也更容易检查。claude 的限制如实写进 `crew agents`：“固定 skill = 追加，不屏蔽用户级 skill”。不用 `--disable-slash-commands`，因为它会把追加的 skill 也一起关掉。
- **影响**：P1（T1.4、T1.8）、P3（T3.2）。

## 系统提示与上岗

### Q2 成员规程的文本放在哪（DESIGN 缺口）

- **问题**：DESIGN 说“档案、规程、记忆、交接进系统提示”，但目录结构里没有规程文件。另外，teamup 的规程依赖 `{report_path}`、`{teamup_home}`，而 DESIGN 第 10 条规定 crew 不管上岗产物，所以规程里不能再写“报告写到 crew 分配的路径”。
- **方案**：A. 编译进二进制（`prompts/protocol.md` 用 `include_str!`）；B. 放在 `~/.crew/protocol.md`，由用户维护，缺失就报错；C. 以 A 为默认，存在 B 时整体覆盖。
- **推荐 C**。开箱即用，用户又能改措辞而不必重新编译；`crew lint` 检查覆盖文件里有没有未知占位符。规程内容按 teamup 的规程瘦身，并按 pi 改版提案的方向控制在约 1.5KB 以内：只保留身份、完成判据（什么算完成、没有可跑检查时用什么证据）、边界、回报方式（`hc send {report_to}`）、记忆用法（`{crew} mem {staff} add …`）、交接写法、必须停下回报的情形。报告放哪、什么格式，写在任务正文里，由项目决定。
- **影响**：P3（T3.1）、P1（lint）。
- **2026-11-27**：不做交接（DESIGN 第 23 条），本条里关于交接的部分不再适用；原推荐保留为当时的决定。

### Q3 系统提示的结构与长度上限

- **问题**：系统提示不落盘，只能作为一个 argv 传入。Linux 单个参数的硬上限是 131072 字节（实测 PAGESIZE 4096 × 32），中文每个字占 3 字节，超过就会启动失败。另外，提示太长会挤占上下文。
- **方案**：A. 只设总上限；B. 分段上限加总上限，超限时拒绝启动并指出是哪一段；C. 超限时截断。
- **推荐 B，拒绝启动，不截断**。截断会悄悄丢掉信息，违反“压缩上下文不会丢”的初衷。数值如下（按 Unicode 字符计；同时断言总字节数 < 96KiB，给 argv 和 hc 留余量）：

| 段 | 上限 | 依据 |
|---|---|---|
| 成员规程 | 2000 字（按模板计，不含占位符展开，PLAN §4.33.5） | 规程约 1.9KB（2026-12-03 加了通信规则） |
| 档案 PROFILE.md | 6000 字 | 现有 9 个员工中最长 3785 字节（scout） |
| 记忆（注入部分） | 由 Q5 的额度保证，≤ 6000 字 | |
| 交接 | 8000 字 | 沿用 teamup |
| **总计** | **24000 字** | 沿用 teamup 首条消息的上限；纯中文约 72KB < 96KiB |

  段的顺序固定为：规程 → 档案 → 记忆 → 交接（PLAN T3.1）。lint 也按这些上限检查现有文件。
- **影响**：P3（T3.1）、P1（lint）。
- **2026-11-27**：不做交接（DESIGN 第 23 条），本条里关于交接的部分不再适用；原推荐保留为当时的决定。

### Q4 首条消息的格式

- **问题**：现在首条消息只承载任务。任务文件属于项目，可以重新读取。需要定的是：首条消息原样发送文件内容、只发路径，还是两者都发；任务文件很大时怎么办。
- **方案**：A. 原样发送文件内容；B. 只发“请阅读 `<绝对路径>` 并执行”；C. 第一行写 `任务文件：<绝对路径>`，空一行，然后是文件全文；超过 16000 字时只发 B。
- **推荐 C**。员工一上岗就能看到全文；上下文被压缩后，也能凭路径重新读取任务。首行是固定的中文文字，也避免了全文以 `-` 或 `@` 开头时被 pi 误当成参数或文件。
- **影响**：P3（T3.1）。

### Q8 `model` 字段怎样翻译

- **问题**：DESIGN 说“交给适配层翻译”，但三家的模型写法不同：pi 是 `provider/id[:thinking]`，codex 的 provider 由配置决定，而且现有 `group/ds-group` 这种模型名本身就含 `/`。
- **方案**：A. 原样传递，只是换成各 agent 的参数名（pi 和 claude 用 `--model`，codex 用 `-m`）；B. 统一用 `provider/model` 写法，适配层拆开（codex 变成 `-c model_provider=… -m …`）；C. 再加一个 `effort` 字段，统一翻译思考强度。
- **推荐 A**。每个员工只绑定一种 agent，写这个员工的人知道该 agent 认什么写法。B 的拆分有歧义（`magpie/group/ds-group` 该从哪个 `/` 拆开？）。思考强度第一版写进 `args`（pi `--thinking`、claude `--effort`、codex `-c model_reasoning_effort=`），不加字段。
- **影响**：P3（T3.2）。

### Q13 `hc run` 的参数、实例名和 label

- **问题**：(1) hc CLI 没有设置环境变量的参数，但员工需要 `CREW_STAFF`，还需要调用方的 PATH（pi 和 codex 装在 nvm 下，脚本头是 `#!/usr/bin/env node`）。teamup 用 `env` 包装，实测 23 次上岗的 `first_message.sent` 全是 `null`：hc 没有把首条消息当作“上岗任务”跟踪，`hc wait --children` 的“任务未送达仍视为工作中”这条保护就失效了。(2) label 前缀；(3) 父终端（Commander）退出时员工是否跟着退出。
- **方案**：
  - (1) A. 继续用 `env` 包装（已验证可用，但没有 hc 的首条消息跟踪）；B. 不包装，直接启动 agent 的绝对路径，把身份通过参数传给 `crew mcp`；PATH 问题交给 hc core 的登录环境（需要用户保证 nvm 在登录 PATH 里）；C. 改用 hc 的 API（`terminal.run` 支持 `env`）而不走 CLI。
  - (3) D. 默认跟随父终端（hc 默认行为，与 teamup 一致）；E. 加 `--outlive-parent`。
- **推荐 A + D**，label 用 `crew=1`、`crew.staff=<s>`、`crew.project=<key>`，实例名是 `<staff>-<仓库名>`（去重后追加 `-2`）。A 是唯一已验证的路径，B 依赖用户的登录环境，C 要对接一个没有文档的 API。T3.5 联调时顺带实测 B 的 `sent` 值；如果 B 能拿到首条消息跟踪，而且用户愿意把 nvm 加进登录 PATH，再切换到 B。D 保持现有行为：Commander 退出就收工，不会留下没人管的员工。
- **影响**：P3（T3.4、T3.5）。

## 记忆与 MCP

### Q5 记忆额度的数值和超限行为

- **问题**：DESIGN 只说要有“单条长度、总量上限”，没给数值。teamup 的常驻记忆是 4000 字，另有最多 40 个 topic 存细节；新版只有一层记忆，没有 topic 可以腾挪。
- **方案**：
  - 数值：A. 单条 300 字、总量 4000 字（teamup 的常驻额度）；B. 单条 300 字、总量 6000 字、最多 40 条。
  - 超限时：C. 拒绝写入，提示先 retire；D. 自动淘汰最旧的非 pinned 条目。
- **推荐 B + C**。只有一层，需要比 teamup 的常驻额度稍宽；条数上限可以防止碎片化。总量对**全部**条目计算，不只算当前项目可注入的那些，这样规则简单，lint 可以直接检查。拒绝而不是自动淘汰，因为新版由员工自己写记忆，自动删掉别的条目是不可见的副作用。pinned 条目也计入额度。**MI2 起改为**按下表的注入成本口径：最多 80 条、标题 60 字、正文 800 字（没有标题的条目仍为 300 字）、注入成本 6000 字。
- **影响**：P1（T1.5、T1.8）、P4。
- **2026-11-26 改写（用户决定，DESIGN 第 8 条，[ADR 0001](adr/0001-memory-index.md)）**：注入改为「索引常驻、正文按需取」后，正文不再全部进系统提示，所以额度改按**注入成本**算。数值：

  | 常量 | 原值 | 新值 | 理由 |
  |---|---|---|---|
  | `MAX_ENTRIES` | 40 | 80 | 碎片化由写入查重挡住；80 × 60 = 4800 < 6000，余量留给置顶条目和没有标题的条目 |
  | `TITLE_MAX_CHARS`（新） | — | 60 | 手写的 37 条标题样例平均 47.8 字 |
  | `ENTRY_MAX_CHARS`（正文） | 300 | 有标题 800；没有标题仍为 300（`UNTITLED_MAX_CHARS`） | 有标题的正文按需取，不占系统提示，合并相近条目要空间；没有标题的条目要全文注入 |
  | `TOTAL_MAX_CHARS` → `INJECT_MAX_CHARS` | Σ 正文 ≤ 6000 | Σ 注入成本 ≤ 6000 | 注入成本：有标题且没有置顶的条目算标题字数，其余算正文字数 |

  仍对**全部**条目计算，所以任何项目下注入的记忆段都不超过 `MEMORY_MAX_CHARS`（6000，Q3），上岗不会因为记忆超限被拒。超限行为不变：拒绝写入、不自动淘汰；只拒绝让用量增加的写入，给旧条目补标题会降低注入成本，超限时也能执行。pinned 仍计入额度，并且按正文计。

### Q7 pinned 与“人 / 员工”的区分；员工能否写别人的记忆

- **问题**：DESIGN 说“pinned 时员工不能改，只有人能改”，但 CLI 是同一个，crew 怎么知道调用的是人还是员工？员工通过 bash 可以调用 `crew mem other-staff add …`，这一点也没定。
- **方案**：
  - A. 以环境变量 `CREW_STAFF` 判断：上岗时 env 包装会注入它（Q13）。有这个变量就是员工模式：不能改 pinned、不能新增 pinned、只能写自己的记忆和交接。没有就是人。
  - B. 加 `--human` 开关：员工也能加，等于没有区分。
  - C. 不区分，pinned 只是一个提示。
- **推荐 A**。不需要额外交互，又能拦住典型的误操作；DESIGN 第 9 条已经声明“只防误操作”，员工 `unset CREW_STAFF` 就能绕过，这一点如实写进 `crew agents` 和文档。日志的 `by` 字段也取自这里。
- **影响**：P4（T4.1、T4.2）、P5。

### Q11 pi 员工怎样拿到记忆工具

- **问题**：claude 可以用 `--mcp-config`、codex 可以用 `-c mcp_servers.*` 按会话注册 `crew mcp`。pi 只读 `~/.pi/agent/mcp.json`（全局）和受信任项目的 `.pi/mcp.json`（违反 DESIGN 第 4 条），**没有按会话注册的方式**（`pi mcp --help` 实测）。全局注册后，所有 pi 会话（包括与 crew 无关的）都会拉起 `crew mcp`，员工身份只能靠环境变量。pi 的 stdio MCP 是否把父进程的环境变量传给子进程，没有实测（一些 MCP 客户端只传 PATH、HOME 等白名单）。
- **方案**：
  - A. 用户执行一次 `pi mcp add crew -- <crew 绝对路径> mcp`，写入全局配置；`crew mcp` 从 `CREW_STAFF` 取身份，没有身份时只暴露一个只读工具，说明“不在 crew 上岗会话中”。
  - B. crew 附带一个小的 pi 扩展（TypeScript），每次上岗用 `-e <path>` 加载，在扩展里注册调用 `crew mem` 的工具。
  - C. 第一版不给 pi 配 MCP，记忆统一通过 CLI 写：规程里给出 `{crew} mem {staff} add …` 的完整命令，pi 用 bash 工具执行。
- **推荐 C，P5 之后再评估 A**。C 对三家 agent 都成立，零配置，不改用户的 pi 配置，身份由 env 包装可靠传递，而且记忆是否真的写进去了可以在 T3.6 试点中直接验证。A 要改用户的全局配置，环境变量能否传到子进程也未验证；B 要引入 TS 代码和 pi 扩展 API，与第一版“只做必要的”冲突。claude 和 codex 在 P5 照常按会话注册 MCP。
- **影响**：P3（规程内容）、P5（T5.3、T5.4）。
- **2026-11-26 改写（用户决定，DESIGN 第 22 条）**：pi 员工也改走 `crew mcp`。当初否掉 A、B 的顾虑已不存在：crew 给 pi 员工生成的 `-e` 扩展里已经用 `pi.registerMcpServer` 追加额外 MCP，按会话注册 `crew mcp` 不改用户的 pi 配置。复盘发现 C 的身份靠 `CREW_STAFF`，员工用 `env -u CREW_STAFF` 就能改别人的记忆，所以员工会话里 CLI 改为只读。

### Q12 MCP 工具清单

- **问题**：DESIGN 说的是“员工读自己的档案 / 记忆，写记忆，写交接”，没说能不能 undo、能不能读别人的数据。
- **方案**：
  - A. 最小集：`crew_profile`（读自己的 profile + PROFILE.md）、`crew_mem_list`、`crew_mem_add`、`crew_mem_update`、`crew_mem_retire`、`crew_handoff_write`；
  - B. 在 A 的基础上加 `crew_mem_undo`、`crew_mem_log`；
  - C. 在 B 的基础上加读其他员工的工具。
- **推荐 B**。员工写错了能自己撤回，比等人来改更省事，undo 本身也有前置检查和日志。不做 C，因为 DESIGN 的原则是分身互不感知，员工之间也不该互相读取。所有工具都只作用于当前身份（Q7），不接受 `staff` 参数。
- **影响**：P5（T5.2）。
- **2026-11-26 增补**：先是增加只读检索 `crew_mem_search`（DESIGN 第 8 条，借鉴项 #2）；同日为「索引常驻、正文按需取」新增 `crew_mem_get {ids}`（按 id 取完整条目，一次 1–10 个，只取自己的；[ADR 0001](adr/0001-memory-index.md)）。现在共 10 个：`crew_profile`、`crew_mem_list`、`crew_mem_search`、`crew_mem_get`、`crew_mem_add`、`crew_mem_update`、`crew_mem_retire`、`crew_mem_undo`、`crew_mem_log`、`crew_handoff_write`。仍然不做 C，也不接受 `staff` 参数。不复用 `crew_mem_search` 按 id 取正文，原因是多个词之间是 AND，语义也混在一起。`crew_mem_add` 新增必填的 `title` 和可选的 `not_same_as`；`crew_mem_update` 能改 `text`、`title`、`project`、`until`，至少给一项（PLAN §4.19 MI2）。
- **2026-11-27**：`crew_handoff_write` 随交接一起删除（DESIGN 第 23 条），工具共 9 个。

## 迁移

### Q14 现有 teamup 员工将来怎样迁移

- **问题**：DESIGN 把迁移列在“以后再说”。但字段映射会影响第一版的格式是否够用，所以现在要先确认方向。现状（只读统计）：9 个员工；常驻记忆共 4 条；3 个 topic；4 份交接，均按项目 basename 命名（如 `habimotion.md`），而新版按路径 key 命名；`role` 和 `reports_to` 是指挥线，`command` 是完整 argv。
- **方案**：A. 人工重新 hire；B. 第一版之后加一个一次性的迁移命令 `crew import-teamup [--dry-run]`；C. 写一个独立脚本，不进二进制。
- **推荐 B，放在第一版之后（P6）**，第一版先不做。映射规则：`command` → `agent`（从 argv 中识别 pi、claude、codex）+ `model` + 其余参数进 `args`（去掉 `env PATH=…` 和 `--no-daemon`）；`reports_to` → `reviews_to`；`role` 丢弃；常驻记忆和 topic 条目合并成 memory.toml（超出额度就停下来让人挑）；交接需要人工确认 basename 对应哪个路径，因为 teamup 只记录了名字。数据量很小，B 的价值主要在可重复执行和 dry-run 审阅；做成命令，测试和凭据扫描可以和 hire 共用。
- **影响**：第一版之后；第一版只需要保证 Q6、Q9 定下的格式能装下这些映射（已核对：能装下）。

## 附录 A：不需要用户决定、已在 PLAN 中定下的点

任务简报列出的示例方向里，以下几项是实现细节，直接在 PLAN 中定下了：

| 示例方向 | 结论 | PLAN 位置 |
|---|---|---|
| 文件锁的实现方式 | std `File::lock`（Rust 1.89 稳定，与 `rust-version` 一致），按员工一把锁 `staff/<name>/.lock`，最多重试 10s | §3.2 |
| MCP 协议版本 | 手写 JSON-RPC；支持 `2025-06-18`、`2025-03-26`、`2024-11-05`，按客户端请求协商，默认 `2025-06-18`；不引入 rmcp / tokio | §2、T5.1 |
| codex 怎样传 developer_instructions | `-c developer_instructions=<crew 自己转义的 TOML 基本字符串>`。不写指令文件，因为 DESIGN 要求不落盘。已在 codex 0.169 二进制中确认存在该配置键 | §3.4、T3.2 |
| 原子写 | 同目录临时文件 → fsync → rename → fsync 目录 | §3.2 |
| 凭据模式 | 沿用 teamup 的 7 条，命中时不回显原文 | §3.2 |
| 退出码与 `--json` | 0 / 1 / 2 / 3，与 teamup 一致 | §3.1 |
| 撤销的粒度与前置检查 | 按 op 撤销；只在条目当前内容等于该 op 的 `after` 时执行；undo 本身也可以撤销 | §3.2 |
| 实例名 | `<staff>-<仓库名>`，32 字符以内，与在线终端重名时追加 `-2` | §3.4 |

### DESIGN 自身的矛盾或缺口（按要求不直接修改 DESIGN，记录在这里）

1. 目录结构里没有成员规程的位置 → Q2。
2. `until = ""` / `project = ""` 与日期类型不一致 → Q6。
3. “pinned 员工不能改，只有人能改”，但没有区分人和员工的机制 → Q7。
4. “项目 key = git 仓库根”与 worktree 并行工作的方式冲突 → Q1。
5. 启动适配表里 claude 的“固定 skill”只能追加，不能像 pi 那样屏蔽其他 skill；记忆工具一列里，pi 的 `crew mcp` 没有按会话注册的方式 → Q10、Q11。

## 附录 B：PLAN 对 DESIGN 的增补（不改语义，可否决）

以下几项是 PLAN 在 DESIGN 命令表之外新增的参数或文件，都是附加项，不改变已有语义。用户不同意可以划掉：

- `crew run` 增加 `--cwd`（指定 worktree）、`--report-to`（默认取 `$HC_TERMINAL_ID`）、`--name`、`--dry-run`、`--json`。
- `crew mem <staff> log`：列出改动日志，方便找到要 undo 的 op。
- 列表和查看类命令支持 `--json`。
- `crew hire --from <dir>`：从现成目录导入员工。
- 交接写入时把旧文件改名为 `handoffs/<key>.prev.md`，留一份给人工找回。（2026-11-27 起不做交接，DESIGN 第 23 条）
- 环境变量 `CREW_HC`、`CREW_PI`、`CREW_CLAUDE`、`CREW_CODEX`：覆盖可执行文件路径，用于测试和非标准安装。
- `~/.crew/cache/claude-plugin/<staff>/`：claude 固定 skill 所需的生成目录，每次上岗重建。
