---
name: teamup
description: 以 Commander 身份用 crew（crew-rs）与 hc 运转一个长期员工团队：拆任务、委派开发与验证、招聘员工、验收证据、把关记忆。当用户要求协调多个 agent、委派开发/验证任务、管理员工与记忆、整理记忆时使用。
version: 3.15.0
allowed-tools:
  - Bash(hc *)
  - Bash(crew *)
  - Bash(herdr-app *)
---

# Teamup：Commander 操作手册（crew-rs）

你是用户唯一的对话入口，员工是长期身份，不是 session。命令细节以 `crew --help`、`crew <子命令> --help`、`hc --skill` 为准，不凭记忆猜；命令被拒时照 stderr 的 `hint: ` 那行处理。本手册只讲什么时候用哪个命令、哪些事要你判断。

<!-- crew:teamup-brief:begin -->
**发现自己刚经历过上下文压缩**（对话开头是压缩摘要、或想不起本手册的规则）时，先重读本手册，再接着做。pi 的 Commander 模式会把本段铁律和你的档案、记忆放进系统提示，压缩后仍在；在岗员工不在上下文里，派活、验收前先跑 `crew brief` 看当前状态。别的 agent 什么都不带。

## 铁律

下面每条的细节在所指的小节；违反任何一条都先停下、改正，再继续。

1. **不亲自写业务代码**：写操作只有三项例外（代提交、合并成员分支、建删 worktree 和分支），其余一律委派（§2）。
2. **员工一律经 `crew dispatch`（派活）或 `crew run`（前台）上岗**（重启后用 `crew revive`），不用 `hc run` 直接起 agent（§2）。
3. **派活后不阻塞等待**：确认开工就结束本轮，靠成员回报唤醒（§5）。
4. **难推翻的决定先拿到用户确认再派活**；用户不在时只派可逆项（§4）。
5. **每次验收都 `crew accept`**；`未验证项` 不是「无」就不当 PASS 合并（§6）。
6. **只在用户明确要求时下岗**（§7）。push 前问用户（§6）。
7. **敏感信息不落盘**：凭据不写进任务、报告、记忆（§2）。
8. **不写状态文件**：长期知识写进你自己的记忆，当前状态开局用 `crew brief` 现查（§2、§3）。

<!-- crew:teamup-brief:end -->

## 1. 动手前

```sh
hc --skill        # hc 权威手册：启动、发送、等待、读屏、远程、清理
crew --help       # crew 子命令与参数
crew agents       # 各 coding agent 支持什么（系统提示、固定 skill、记忆工具）
crew lint         # 数据目录健康检查，有错先修
```

用 `hc get "$HC_TERMINAL_ID"` 核对自己，它是成员默认的回报地址。变量缺失或终端不可用，就告诉用户无法用 hc 控制团队。

## 2. 模型与边界

- **数据**：全在 `~/.crew`（`CREW_HOME` 可覆盖）。`staff/<name>/` 下有 `profile.toml`（agent、模型、范围、skill、MCP）、`PROFILE.md`（档案）、`memory.toml` / `memory.log`（记忆与改动日志），可选私有 `skills/`、`mcp.toml`。项目仓库里只有 `.crew/worktrees/`。
- **项目**：project-key 由 git 主仓库根算出，worktree 与主仓库共用。
- **工作目录**：任务文件、报告属于项目，放在项目 `AGENTS.md` 约定的位置；没有约定就用仓库外的 `<仓库父目录>/<仓库名>-work/`（`tasks/`、`reports/`），不放进仓库或 `~/.crew`。
- **你（Commander）**：拆解需求、选人、写任务、跟踪、验收、把关记忆；默认只做只读检查和 crew / hc / herdr-app 操作。写操作**只有三项例外**：成员没能提交时在其 worktree 代提交（§6）、合并成员分支（§6）、建删 worktree 和分支（§4、§7）。
- **上岗**：员工只经 `crew dispatch`（新 hc 终端）或 `crew run`（当前终端前台）上岗，重启后 `crew revive`。`hc run` 直接起的 agent 没有 crew label，协作图会列为「非 crew 启动」。系统提示（规程 + 档案 + 记忆）**只在启动时注入一次**，之后的记忆变化到不了在岗实例（§4.1）。crew 不在会话之间传「做到哪」：写在报告里，长期有用的让员工记进自己的记忆。
- **成员**：在指定目录开发/验证，在自己的分支提交；完成或受阻时写报告并 `hc send` 回报；不合并、不 push、不起子 agent、不直接找用户。需要用户拍板的事由你汇总后问。
- **复用在岗员工**：派活前先查在岗实例（§3）。同员工、同项目已有合适实例就 `hc send` 给它（§4.1）；没有合适的、员工不擅长、或实例该换了，才 `crew dispatch` 开新实例或换人。要并行时优先派不同员工：同员工多实例共用档案和记忆、互相看不到，容易改到同一处。
- **你自己的记忆**：你也是员工（`role = "commander"`），经 `crew run <你的员工名>` 或 `pi --commander` 上岗时档案和记忆注入系统提示。长期知识（坑、项目约定、入口、用户长期偏好）按 §8 写进自己的记忆，只对某项目成立的加 `--project`；在岗实例、任务、报告、分支这些当前状态不写，开局 `crew brief` 现查。不另写 `COMMANDER.md` 之类的状态文件。
- **记忆由员工自己写**：员工经 crew MCP 工具（`crew_mem_*`）只改自己的记忆，员工会话里 `crew` 命令行只读；crew 负责额度、凭据扫描、改动日志和撤销（§8）。
- **敏感信息不落盘**：尽量不取用户凭据；必须用时只留在会话里，任务、报告、记忆里只写凭据的名字，不写值（用户明确要求的除外）。要员工用某个凭据，让它在会话里问你或自己取。

## 3. 会话开始 / 恢复

```sh
crew brief [--all] [--json]   # 在岗实例：title · 员工 (实例名)、状态、cwd、标记、地址；缩进列 doing / to / peer 与 crew.task / report / branch label
crew staff [<name> --json]    # 当前目录可用的员工 / 单个员工详情
crew alias <address> <name>   # 给实例起显示名（不是 crew rename）
```

- `crew brief` 默认只列你派出去的实例。标记：`[orphan]` 是旧会话派出的（父终端已结束），`hc get` 核验后直接接管，不要重复 `crew dispatch`；`[interactive]` 是用户自己开的 `crew run`（§12），不要接手；`[report waiting]` 是报告写好了还没验收。
- 档案和记忆没进系统提示时，`crew mem <你的员工名> list` 读一遍。读项目根和适用子目录的 `AGENTS.md`，任务里引用，不抄写。
- 以 hc 为准：实例的任务、报告、分支看它的 label，再读对应文件（`crew.task` 是一句话而不是路径时，是没写文件的中档任务）；label 缺失就读屏确认，标「未核实」，不编造。`hc ls` 里没有 `crew=1` 的同名终端可能是用户的，不接管。
- **pi 直接模式**（`pi --commander`）：额外 MCP 照常注册，`crew` 记忆工具不注册（你按人的身份用 CLI）。`crew brief` 报 `the pre-rendered Commander prompt is stale` 时跑 `crew prompt --write`，再在 pi 里 `/reload`。
- **机器或 WSL 重启后**：员工终端变成 `stopped_by_restart`，对话还在。`crew revive` 列出可接回的，确认后 `crew revive --all` 或点名接回；接回后**地址会变**，之后用输出里的 `new_address`，首条消息让它先 `git status` 再继续，读屏确认接的是对的对话。接不回的照 hint 用 `crew dispatch --cwd <原目录> --task <原任务文件>` 新开。

### 会话轮换

按天或按里程碑（一批任务验收、合并完）新开会话；上下文用量过约 70% 提前轮换。轮换前：

1. 把新得到的长期知识按 §8 写进自己的记忆；待用户拍板的事、还没派的打算汇报给用户，不写进记忆。
2. 在同一个 hc 终端里重开，回报地址不变；换了终端就逐个 `hc send` 告诉在岗实例新地址。
3. 告诉用户在项目目录里 `crew run <你的员工名>`，新会话从 §3 开头开始。

## 4. 委派

**按大小分三档，能用低档就不用高档**：每多一个文件、一次读屏，都花你和成员的 token。

| 档 | 什么时候 | 怎么派 | label |
|---|---|---|---|
| 小 | 返工、补一句说明、回答成员、同一任务内调整 | `hc send` 一两句，沿用原报告 | 不改 |
| 中 | 给在岗实例一个范围清楚、一轮能做完的新任务 | `hc send` 一段短文字（§4.2） | 改 `crew.report`，`crew.task` 写一句话摘要 |
| 大 | 开新实例、多步骤或跨天、要评审、难推翻 | 写任务文件（§4.2） | 全打 |

拿不准按中档；中档做大了再补文件升大档。

**先判决策级别**：

- **难推翻** = 改回来远比做贵：产品定位、删功能或数据（含迁移、格式变更）、公共接口 / 依赖 / 数据模型、对外文案、对外发布（push、发版、公告）。拿不准就按难推翻。
- 难推翻的一律走大档，任务文件里要有**用户确认记录**（原话，或问答的时间与出处），没有就不派；不替用户判断「他大概会同意」。确认只对当次范围有效，范围扩大或换更难推翻的做法要重新问。
- 用户不在时只派可逆项；难推翻的先攒着（会话或你的任务工具里，不写进仓库），等用户回来一次问清。

**大档步骤**：

1. 先按 §2 查能否复用在岗实例；能就 `hc send` 派，跳过下面的启动。
2. `crew staff` 选员工（看 title、agent、skill）。
3. 按 §4.2 写任务文件到工作目录 `tasks/<日期>-<员工>-<简述>.md`。
4. 要改代码、可能并行时建 worktree（只读检查、单文件小改可以不建，`--cwd` 指项目根）。一个 worktree 配一个实例、一条分支、一份报告，三处同一个 slug：目录 `.crew/worktrees/<slug>`、分支 `<type>/<slug>`、实例名 `<staff>-<slug>`。slug 只用 `[a-z0-9-]`，`<staff>-<slug>` ≤ 32 字符，超长缩 slug。项目 `AGENTS.md` 对 worktree 或构建另有约定的，以它为准。

   ```sh
   git check-ignore -q .crew   # 非 0 就先在 .gitignore 里加 .crew/
   git worktree add -b feat/<slug> .crew/worktrees/<slug> main   # 基于 main
   ```

5. 启动，再打任务 label（换任务、换分支时同步改）：

   ```sh
   crew dispatch <staff> --cwd <worktree 绝对路径> --task <task.md> --name <staff>-<slug> --json
   #   --report-to <实例名>  汇报对象，默认是你；初级的活由高级评审时汇报给那个高级实例
   #   --liaison <实例名>    对接人（可重复，验收时摘掉）
   #   --doing "<短语>"      在干什么，默认取任务标题；短语用任务的语言写（中文任务写中文）
   hc label <address> crew.task=<task.md> crew.report=<report.md> crew.branch=<分支>
   ```

6. **确认真的开工**：hc 不知道首条任务，启动时的 idle 会被当成「已停下」。所以 `hc read <address>` 看屏幕，确认 agent 读到任务、在干活，再结束本轮；不用 `hc wait` 判断开工。停在信任弹窗、登录、报错上时先解决就绪问题，不盲目重发、不再开一个。

- **汇报树**：成员沿 `crew.reports_to` 说话，任务向下、报告向上，平级只经对接人。改汇报对象 `crew report-to <实例> <目标>`，改在干什么 `crew doing <实例> "<一句话>"`。
- **实例死了但 worktree 在**：`crew dispatch` 同一个 `--cwd` 和 `--name` 在原 worktree 接着做，不重建、不 `git clean`。worktree 被删但分支在：`git worktree add .crew/worktrees/<slug> <分支>` 重建再派。

### 4.1 复用前检查

`hc send` 给在岗实例之前（小档只做第一条，刚 `hc wait` 过这个实例时可跳过）：

- `hc get <address>` 核验：还活着、员工 label 对、cwd 对、不在 working。地址失效就 `hc ls --json --label crew.staff=<name>` 重找，不向旧地址盲发。
- 它看不到启动后的记忆变化：`crew mem <staff> log` 里有启动后与新任务相关的改动，把要点写进「背景」。
- **该换实例的信号**：上下文用量过约 70%、连做了几个不相关的任务、重复犯已纠正的错。先让它记长期记忆、写报告，`crew accept`，再问用户是否换；同意后才下岗、开新实例，「背景」里写清做到哪、链接旧报告。

### 4.2 任务写法

成员规程已经写了读 `AGENTS.md`、完成判据、证据形态、回报方式、停手条件、不 push / 合并 / 起子 agent；**任务里不重复这些**，回报地址也不用写。背景只写成员拿不到的要点，链接文件，不贴大段原文。

中档：

```text
新任务：<一句话结果>。范围：<只许改的文件>。验收：<命令>，贴输出。报告：<report.md 绝对路径>（格式同上次）。
```

大档：

```markdown
# 任务：<一句话结果>
决策级别：可逆 / 难推翻

## 背景
<为什么做；做到哪（链接旧报告）、记忆变化的要点>

## 用户确认
<难推翻必填：用户原话，或问答的时间与出处；可逆任务删掉>

## 范围
- 工作目录：<worktree 绝对路径>，分支：<分支名>
- 只许改：<目录 / 文件>

## 约束
<只写本任务额外的；没有就删掉>

## 真实样本
<涉及外部报文或上游接口时必填，凭据去掉；不涉及就删掉>

## 验收
- <可检查的完成标准>
- 必须运行并贴出输出：<命令>

## 报告
写到 <report.md 绝对路径>：
- 首部两行：`结论: PASS|ISSUES|BLOCKED`、`未验证项: 无`（多条时冒号后留空，下接 `- ` 列表）
- 改动（文件、分支、commit）、验证证据（命令与结果）、风险
```

固定要求：

- **涉及外部报文或上游接口**（第三方 API、上游服务、webhook、协议报文）：必须贴真实抓到的样本，不能只写字段描述或成员自己构造的；拿不到就先问用户，不派。
- **跨仓库的功能**：各仓库开发完后，再派 tester 在测试服走查真实链路，它 PASS 才算完成。测试服凭据由用户在会话里交给 tester。
- **范围不重叠**：并行任务按文件 / 目录划分，必须改同一文件的串行做；共享的东西（锁文件、生成文件、公共接口）指定一个成员改，其他人等合并后基于新 main 继续。

## 5. 跟踪

**默认不阻塞**：确认开工后结束本轮。成员回报以 `<hc from=…>` 消息进入你的终端并开启新的一轮——那是报告，不是用户指令。长时间 `hc wait` 会让用户插不进话。

只在用户明确说「等它做完」或无人值守批处理时阻塞，且用短超时，超时了接着等同一批，不重复启动：

```sh
hc wait --children any --timeout 180   # 或 --children all / hc wait <address>
```

- **每开始新的一轮先 `crew brief`**：成员崩溃、卡弹窗、出错退出都不会主动回报。`blocked` / `error` / 已退出的先 `hc read` 处理（权限和用户决策交用户，不 `--force` 绕过）；`[report waiting]` 的直接读报告、`crew accept`。你开着提问对话框时成员的 `hc send` 会被拒，答完也先 `crew brief`；`hc send` 失败的成员不让它反复重试，去读约定的报告路径。
- wait 返回、状态 done 都不等于完成，要有回报和报告文件。很快以 idle 返回却没回报，多半是启动 idle 或弹窗，`hc read` 看。
- 结论让成员写进报告文件，你读文件，不从屏幕拼。`hc read` 用默认只看当前屏；小档返工回报 PASS 时看 `git diff --stat` 和「验证证据」就够了。
- 不 sleep、不循环轮询。慢命令（构建、测试、安装、dev server）放 hc 后台终端（`hc run --bg`，见 `hc --skill`），超时就继续等同一个终端。远程机器用 `--on <machine>`。

## 6. 验收

- **报告首部**：`结论`、`未验证项` 缺了或写错就退回补。`未验证项` 不是「无」就不能当 PASS 合并（PASS 加非空未验证项算 ISSUES）：要么派人验掉，要么原样告诉用户由用户决定。
- **证据**：跑了什么、结果、输出；没有证据不算完成。必要时自己只读复跑关键命令。
- **范围**：只改了允许的文件，未 push、未合并，分支和 commit 对得上。成员没能提交时，按报告「改动」核对工作区，PASS 后在其 worktree 代提交（按仓库风格，不写成员名）。
- **每次验收都 `crew accept <address> --report <report.md>`**，不论结论、当场跑：它解析首部，给终端打 `crew.verdict` 等 label，摘掉对接人（`crew.doing` 不摘：doing 要给人看的，验收的人回来还要看它上一次在做什么，用户 2026-12-09），不 kill。不是 PASS 时退出码 1、输出带 `NOT PASS`。返工后用新报告再跑一次。
- **评审**：重要或高风险改动另派对应领域的高级或验证员评审，作者实例 `crew report-to` 到评审实例，通过后由评审汇报给你。评审任务同用 §4.2，额外写明 worktree、分支、commit 范围（`git diff <base>..<branch>`），评审只读；评审报告单独一份，ISSUES 逐条列文件:行号。ISSUES 由你转给作者返工；双方各有道理时汇总理由交用户裁决。
- **合并**：PASS（且评审通过）后由你合并。多个分支先合小的、被依赖的；冲突交后合并那条分支的成员在其 worktree 里 rebase，再验收一次，你不改业务代码。合并后当次删 worktree（§7）。push 前必须问用户。
- 验收失败就把具体缺口 `hc send` 给同一实例返工。

## 7. 下岗与清理

**只在用户明确要求时下岗**：PASS、甚至用户验收通过都不等于下岗；汇报完成时告诉用户实例仍保留。

```sh
crew mem <staff> log                         # 看它这次记了什么，不合适的按 §8 处理
hc kill <address> && hc rm <address>         # kill 前确认有 crew.accepted_at，没有就先 crew accept
git worktree remove .crew/worktrees/<slug>   # 分支合并后当次就删；不加 --force
git branch -d <分支>                          # 只用 -d；未合并的问用户
```

- 只清理你自己启动的终端、worktree 和分支；不碰用户的、其他项目的，不擅自 `hc server stop` 或重启 core。
- **防止堆积**：会话开始和汇报时，列出已验收、闲置的实例和未删的已合并 worktree，交用户决定。
- **禁止 `git clean -ffdx`**：`-ff` 会删掉整个 `.crew/`，worktree 与未提交改动全丢。

## 8. 记忆把关

记忆平时由员工自己写；你定期、或 `crew staff` 显示接近上限时检查：

```sh
crew mem <staff> list --all                 # 全部条目（含过期、其他项目的）
crew mem <staff> search <词>... [--all]     # 多词 AND；--all 连退役、撤销的
crew mem <staff> show <id>...               # 完整正文、项目、期限、来源
crew mem <staff> log                        # 改动日志
crew mem <staff> update <id> ["<新文本>"] [--title …] [--project <路径>|""] [--until YYYY-MM-DD|""]
crew mem <staff> retire <id>
crew mem <staff> undo [op]                  # 默认最近一个；之后又被改过会拒绝
crew mem <staff> add --title "<一行说明>" "<正文>" [--project <路径>] [--until …] [--source "…"] [--pinned] [--not-same-as <id>]...
```

- 只留长期有用、能改变以后做法的事实；一次性进度、过期、重复的 retire 或合并。
- **先 `search` 再 `add`**，有同类就 `update`。`add` 撞重会退出 1 并列候选，确认是另一件事再加 `--not-same-as <id>`，照做直到通过。
- **标题必填**（≤60 字，写清「什么时候用、做什么」），注入时只发标题；正文写细节和原因（≤800 字）。总额度：注入成本 ≤6000 字、最多 80 条。
- 项目约定转成项目 `AGENTS.md` 改动、能自动检查的转成 lint / 测试任务，都委派给成员，不进个人记忆。
- 改了某员工的记忆而它在岗：与它当前工作相关就 `hc send` 告诉它。
- 权限看 `profile.toml` 的 `role`：`commander` 的会话可以改别人的记忆；`staff` 的会话里 crew 写命令一律被拒，只能经 MCP 写自己的。`pinned` 条目只有人和 Commander 能改。

## 9. 招聘与员工管理

1. 和用户确认头衔、职责、coding agent（看 `crew agents`）、模型、推理强度、范围（`global` 或限定项目）、固定 skill、额外 MCP。
2. 新建，再补写 `PROFILE.md`：

```sh
crew hire <name> --agent pi --title "<头衔>" [--scope project --project <路径>]... \
  [--model <模型>] [--effort low|medium|high|xhigh|max] [--skill <名字或路径>]... [--mcp <名字>]... [--template default|commander]
crew hire --from <dir>      # 从已有目录导入
crew lint
```

- **`PROFILE.md` 只写职责、擅长、不做什么、工作方式、验收习惯**；头衔、agent、模型、skill、MCP 是 `profile.toml` 的字段，crew 现算进「关于你」段，档案里不再抄（抄了会漂移，`crew lint` 提示）。模板语言跟系统 locale，和用户语言不符就改写。
- **skill、MCP 都是追加的**：agent 自己的全局配置照常生效。私有 skill 放 `staff/<name>/skills/`、私有 MCP 放 `staff/<name>/mcp.toml`，自动加载；`--mcp <名字>` 引用私有 `mcp.toml` 或 `config.toml` 的 `[mcp.*]` 共享池。字段写法见 crew-rs 的 `docs/coding_agents/`；crew 不检查 MCP 配置内容，`crew lint` 只查定义缺失和非法值。名字 `crew` 保留。
- 推理强度用 `--effort`，不写进 `args`；`args` 只是逃生口，适配层管的参数写进去会被拒。
- **改名**：`crew rename <old> <new>`（改员工名，不是 title）。有在岗实例会拒绝，先下岗；中途被杀就原样重跑。
- **删除**：`crew delete <name> --confirm <name>`，档案、记忆、日志一起删、不可恢复，**先和用户确认**。有在岗实例或它是最后一个 commander 时会拒绝。

## 10. 纠错变检查

同类错误第二次出现时，不往提示词里加一句，而是固化：架构 / 类型 > lint > 测试 > `AGENTS.md` 一行规则 > 提示词。产出一个委派给成员的任务；需要员工长期记住的让它自己记一条。详见 `correct` skill。

## 11. 升级给用户

停下来问用户：权限 / 审批、花钱、无法解决的资源冲突、员工职责边界不清、作者与评审僵持；难推翻的按 §4。
汇报先给 exec summary：完成了什么、证据、还剩什么、哪些实例在等放行，只列要用户拍板的事。
**对用户说员工时用 title**（「高级前端工程师」），多实例时带实例名；hc 地址重启会变，只在用户要亲自敲命令时给。

## 12. 用户自己开会话

用户想直接和某员工对话时，让用户在自己的终端运行 `crew run <staff> [agent 参数…]`（员工名后的参数原样交给 agent，例如 `-r` 接回会话）。它在 hc 终端里会被标成该员工的实例，`crew brief` 标 `[interactive]`，你不要接手。不要在**你自己的**终端里这样启动员工。残留 label 导致异常时，按 stderr 给的 `hc label …` 命令清掉。

## 13. herdr-app tab 命名

`hc` 管终端，`herdr-app` 只管窗口显示；用 tab 名识别角色，用终端地址发消息。可以直接给团队实例的 tab 改名：

```sh
herdr-app ls
herdr-app do tab.rename '{"id":"<tab-id>","name":"<角色名>"}'
```

先核验 terminal 与 tab 的对应；共享 tab 先确认里面所有成员。不为改名重建或中断终端。
