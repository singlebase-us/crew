# crew

**让 coding agent 带着档案、记忆和交接上岗。**

*Give your coding agents a profile, a memory, and a handoff — as plain files on your machine.*

`0.0.1` 早期版本：命令和 `--json` 结构都可能变 · Rust ≥ 1.89 · Linux / Windows / WSL2（macOS 未实测）

**crew 不是又一个编排器，是 coding agent 的人事档案**：谁是谁、记得什么、上次在这个项目做到哪。开终端、并行跑交给 herdr<!-- 链接：herdr 公开地址待用户提供 -->（`hc`）。

crew 把 coding agent 变成有名字的「员工」：每个员工有自己的档案和记忆，每个项目有一份交接。`crew run` 每次上岗都把它们写进系统提示，新会话不用从头交代。数据是 `~/.crew` 里的 TOML 和 Markdown，项目仓库里不放任何文件；crew 本身是一个没有常驻服务的二进制。

<!-- 截图：协作图，待重截 -->

[亮点](#亮点) · [为什么是 crew](#为什么是-crew) · [快速开始](#快速开始) · [命令一览](#命令一览) · [常见问题](#常见问题) · [对比依据](docs/comparison.md)

## 亮点

- **记忆由员工自己写，crew 负责把关**：条数和字数有上限（[DESIGN 第 8 条](docs/DESIGN.md#决定)），含凭据就拒写，每次改动都记日志，可以撤销。
- **每个项目一份交接，下次上岗自动带上**：档案、本项目的记忆和交接一起写进 pi / Claude Code / Codex 的系统提示。

把关只防误操作，不是沙箱（员工和 crew 是同一个系统用户）。

- **纯文件，项目零侵入**：员工数据都在 `~/.crew`（TOML + Markdown），可以直接读、diff、备份；项目仓库里不放任何文件。
- **一个二进制，没有常驻服务**：CLI、stdio MCP、本机网页都在同一个 `crew` 里，网页资源编进二进制；`crew serve` 在前台跑，Ctrl-C 就退出。
- **人用网页，agent 用 CLI 和 MCP**：在网页上看、改档案、记忆、交接，招聘、归档；agent 通过 `crew` 命令或 `crew mcp` 读写自己的记忆。网页只绑 127.0.0.1，并且要带 token。
- **协作图**：在网页上看谁在干活、谁给谁发了消息、刚调了什么工具。只读 agent 的会话文件，不取任何正文。
- **重启后接着干**：机器或 WSL 重启以后，`crew revive` 按原员工、原目录、原实例名把员工重新拉起来，并接回原会话。

[快速开始](#快速开始) · [设计](docs/DESIGN.md) · [架构图](docs/arch/01-entry.md)

## 为什么是 crew

你可能遇到过这些情况：

- **每开一个新会话，agent 都从零开始。** 踩过的坑、项目约定、做到哪一步，都得再交代一遍。
- **记忆越积越乱。** 过时的、重复的、不该记的（比如一段 token）混在一起，不知道是哪次写进去的，删错了也找不回来。
- **换个 agent 接手，上下文就断了。** 上午用 Claude Code 做到一半，下午换 Codex，它不知道上午发生了什么。
- **编排工具管「怎么同时跑很多个」，不管「这个 agent 是谁、该记得什么」。** 开了十个终端标签，关掉就什么都不剩。

### crew 补上的那一块

身份、记忆、交接，市面上的工具分散着做：有的管身份，有的管记忆，有的管交接。crew 把它们放在同一个员工身上，而且不用起服务。

1. **记忆归员工自己，写的时候就把关。** 记忆层工具大多按项目共享一份、自动捕获、事后整理；crew 的记忆属于某个员工，由它自己写；写入时就检查上限、拒收含凭据的内容，每次改动记日志、可以按操作撤销，不需要另一个 agent 当裁判。
2. **档案、记忆、交接，上岗时一次带齐。** `crew run` 把档案、它在本项目的记忆和上次的交接一起写进系统提示。员工用哪种 agent 写在它的 `profile.toml` 里；换成另一种，带的还是同一份档案、记忆和交接。
3. **整支团队就是几个文本文件。** 编排器和记忆层通常要一个 daemon、worker 或 server，再加一个数据库；crew 的员工数据是 `~/.crew` 下的 TOML 和 Markdown（改动日志是 JSONL），想看就 `cat`，想备份就 `cp`。

### 和其他工具的分工

按各产品截至 2026-11 的 README 整理，未实测；同一类里各产品不尽相同，逐格出处见 [docs/comparison.md](docs/comparison.md)。

| | 编排器 / 工作台<br/>（如 OpenRig、Paperclip、Orca） | 终端层<br/>（如 cmux、herdr） | 记忆层<br/>（如 claude-mem、ai-memory、PowerContext） | 团队配置同步<br/>（如 TeamAI） | **crew** |
|---|---|---|---|---|---|
| 主要解决 | 多个 agent 怎么分工、并行、汇报 | 多个会话怎么看、怎么切 | 跨会话记住发生过什么 | 团队共用 skills / rules / agents | 每个 agent 是谁、记得什么、上次做到哪 |
| 有名字、跨会话不变的 agent 身份 | 有 | 无 | 无（按人或按项目） | 有 agent 定义，没有运行期身份 | 有：员工档案 |
| 记忆归某个 agent 自己 | 部分 | 无 | 无（按项目或 scope 共享） | 无（learnings 团队共享） | 有：每个员工一份，条目可限定到项目 |
| 记忆写入时把关 | README 未提 | — | 部分：清洗、`<private>` 标签、审核 | README 未提 | 有：条数和字数上限（[DESIGN 第 8 条](docs/DESIGN.md#决定)），凭据拒写 |
| 记忆改动可追溯、可撤销 | README 未提 | — | 部分：审计日志、修订历史 | 走 git | 有：`crew mem log` / `undo` |
| 按项目的交接 | README 未提 | 无 | 部分有 | 无 | 有：员工 × 项目各一份 |
| 上岗时注入 | 角色和上下文（部分） | 无 | 记忆 | 配置 | 档案、本项目记忆、交接一起 |
| pi / Claude Code / Codex | 多数支持 | 多数支持 | 多数支持 | 支持 | 支持（pi 一等，claude / codex 差异见 `crew agents`） |
| 存储 | 多为 SQLite 或 PostgreSQL | — | SQLite 或 server；也有以 Markdown 为本体的 | git 仓库 | 纯文本文件 |
| 常驻进程 | 要（daemon、server 或桌面 App） | 要（终端 App） | 要（worker 或 server） | README 未提 | 不要 |
| 并行调度、worktree、沙箱、远程 | 强项 | 部分 | 无 | 无 | 不做，交给 herdr 和这类工具 |

### crew 不做什么

- **启动、调度、并行跑 agent，管 PTY**：交给 herdr（`hc run` / `hc wait`）。
- **沙箱**：把关只防误操作；员工和 crew 是同一个系统用户，绕过 CLI 直接改文件拦不住。
- **常驻服务、云端、账号**：`crew serve` 在前台运行，只绑 127.0.0.1。
- **建 worktree、审 diff、远程或手机入口**：这是工作台类工具的强项；`crew run --cwd` 只是在你给的目录里上岗。
- **自动从会话里抓记忆**：这是取舍。记忆由员工通过 `crew mem` 或 `crew mcp` 显式写，少而准、每条可追溯可撤销。

## 它是怎么工作的

```mermaid
flowchart LR
    U["你 / Commander"] -->|"crew hire / run"| CLI["crew 命令行"]
    U -->|浏览器| WEB["crew serve 网页"]
    CLI --> D[("~/.crew<br/>员工 · 记忆 · 交接")]
    WEB --> D
    CLI -->|"hc run"| HC["herdr hc"]
    HC --> A["pi / claude / codex 员工"]
    A -->|"crew mem / crew mcp"| D
```

- **员工**是 `~/.crew/staff/<name>/` 下的几个文件：`profile.toml`（用哪个 agent、模型、skill、范围）、`PROFILE.md`（岗位档案）、`memory.toml`（记忆）、`memory.log`（改动日志）、`handoffs/`（按项目的交接）。
- **上岗**：`crew run` 现算系统提示（成员规程 + 档案 + 本项目的记忆与交接），用 `hc run` 在新终端里启动对应的 agent。
- 三个入口共用一套库：人用网页，pi 员工用命令行，claude / codex 员工用 `crew mcp`（stdio）。详见 [docs/DESIGN.md](docs/DESIGN.md)。

## 快速开始

### 1. 准备

| 依赖 | 用途 |
|---|---|
| Rust ≥ 1.89 | 编译 `crew` |
| Node ≥ 22.12、pnpm 10 | 构建内嵌网页（产物不入库，编译前必须先有） |
| herdr-core 的 `hc` | `crew run --task`、`crew revive`，网页上的归档、在岗实例与协作图；招聘、改记忆与交接、不带 `--task` 的 `crew run` 不需要它 |
| pi / claude / codex 至少一个 | 员工实际运行的 coding agent（`crew agents` 查看是否找到） |

### 2. 从源码安装

```bash
make web                 # pnpm install --frozen-lockfile && pnpm build，生成 web/dist/
make release             # 可选：只构建，产物 target/release/crew
cargo install --path .   # 装到 ~/.cargo/bin/crew
crew --version           # crew 0.0.1
```

没先跑 `make web` 时，cargo 会在 `build.rs` 阶段报「缺少前端产物」并提示先跑它。

> PATH 上如果还有别的 `crew`（例如早期的 Python 版），`crew serve --help` 里不会有 `--no-open`。先移走它，或用绝对路径调用。

### 3. Windows 安装包

在 Linux / WSL 里交叉编译（需要 `mingw-w64` 和 `rustup target add x86_64-pc-windows-gnu`；没装 NSIS 时脚本用 `apt-get download` 取到 `target/tools/nsis`，不需要 sudo）：

```bash
make desktop-installer   # 产出 target/installer/crew-<版本>-x64-setup.exe
```

安装包按用户安装到 `%LOCALAPPDATA%\Programs\crew\`，带桌面外壳和同版本的 `crew.exe`；启动时选「本机」或某个 WSL 发行版（WSL 里的 crew 需要自己装）。原生 Windows 的数据在 `%USERPROFILE%\.crew`，和 WSL 里的 `~/.crew` 是两份。见 [docs/arch/03-deploy.md](docs/arch/03-deploy.md)。

### 4. 第一个员工

想先试用、不动 `~/.crew`，就先 `export CREW_HOME=$(mktemp -d)`。

```bash
crew hire reviewer --agent pi --title 代码评审
# 已 hire reviewer（代码评审，agent=pi，scope=global）

crew staff                                   # reviewer  代码评审  pi  global  0
crew run reviewer --task task.md --dry-run   # 只打印完整的 hc 命令和系统提示，不启动
crew run reviewer --task task.md             # 在新的 hc 终端里上岗，任务文件全文作首条消息
crew run reviewer                            # 不带 --task：在当前终端开交互会话
crew serve                                   # 打印带 token 的 http://127.0.0.1:7878/?token=… 并打开浏览器
```

`crew serve` 只监听 127.0.0.1，前台运行，Ctrl-C 退出。之后编辑档案、记忆、交接，招聘和归档都可以在网页上做；派活、发消息仍走 `crew run` 和 `hc`。

## 命令一览

| 命令 | 作用 |
|---|---|
| `crew hire` | 新建员工，或 `--from <目录>` 导入 |
| `crew staff [name]` | 列出当前目录可用的员工，或查看一个 |
| `crew run <staff>` | 上岗：`--task` 派活到新 hc 终端，`--dry-run` 只打印 |
| `crew revive` | 机器 / WSL 重启后，把停掉的员工接回原会话 |
| `crew mem <staff> list\|add\|update\|retire\|undo\|log` | 查看和修改记忆 |
| `crew handoff <staff> --from <文件或 ->` | 保存当前项目的交接 |
| `crew agents` | 支持的 agent 及各自能力 |
| `crew lint` | 检查数据目录 |
| `crew mcp` | 以某个员工的身份提供 stdio MCP（给 claude / codex） |
| `crew serve` | 本机网页 |

列表和查看类命令都支持 `--json`。退出码：`0` 成功，`1` 校验失败或拒绝，`2` 用法错误，`3` 外部命令（hc、git、agent）失败。

## 支持的平台与 agent

- 平台：Linux、Windows 原生、Windows + WSL2；macOS 走与 Linux 相同的 unix 代码路径，还没在 Mac 上实测。
- agent：pi 是一等公民；claude、codex 尽力兼容，差异由 `crew agents` 列出（例如 codex 不支持按会话追加 skill）。

## 常见问题

**已经有管持久角色团队的编排器了，crew 还有什么用？**
编排器管团队拓扑、启动和消息；crew 管每个员工的档案、记忆和交接，自己不编排、不起服务。两者在不同的层，crew 的启动交给 herdr。

**记忆层工具会自动记，crew 要员工自己写，不是倒退吗？**
是取舍。自动捕获量大，也更容易堆成噪音；crew 只收员工主动写的、有上限的条目，每次改动都能追溯和撤销。和自动捕获类工具一起用的情况没有实测过。

**把 agent 叫「员工」是不是拟人化？**
「员工」只是数据单位：`~/.crew/staff/<name>/` 下的几个文件。上面说的都是能检查的东西：上限、日志、撤销、文件。

## 文档

- [docs/DESIGN.md](docs/DESIGN.md)：设计决定与每条的验证方式
- [docs/comparison.md](docs/comparison.md)：和其他工具的对比依据（按 README，未实测）
- [docs/PLAN.md](docs/PLAN.md)：模块、依赖选型、各阶段的验收
- [docs/arch/](docs/arch/)：架构图（入口、数据与进程、部署、前端构建、协作图）
- [docs/QUESTIONS.md](docs/QUESTIONS.md)：待定问题
- [AGENTS.md](AGENTS.md)：参与开发的约定（提交前跑 `make check`）

## 许可证

待定。
