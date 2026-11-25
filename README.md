# crew

**让 coding agent 带着档案、记忆和交接上岗。**

*Give your coding agents a profile, a memory, and a handoff — as plain files on your machine.*

`0.0.1` 早期版本：命令和 `--json` 结构都可能变 · Rust ≥ 1.89 · Linux / Windows / WSL2（macOS 未实测）

crew 把 coding agent 变成有名字的「员工」：每个员工有自己的档案和记忆，每个项目有一份交接。`crew run` 每次上岗都把它们写进系统提示，新会话不用从头交代。数据是 `~/.crew` 里的 TOML 和 Markdown，项目仓库里不放任何文件；进程交给 herdr<!-- 链接：herdr 公开地址待用户提供 -->（`hc`）管理，crew 本身是一个没有常驻服务的二进制。

<!-- 截图：协作图，待重截 -->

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
- agent：pi 是一等公民；claude、codex 尽力兼容，差异由 `crew agents` 列出（例如 codex 不支持按会话追加 skill），详见 [docs/coding_agents/](docs/coding_agents/README.md)。

## 文档

- [docs/DESIGN.md](docs/DESIGN.md)：设计决定与每条的验证方式
- [docs/PLAN.md](docs/PLAN.md)：模块、依赖选型、各阶段的验收
- [docs/arch/](docs/arch/)：架构图（入口、数据与进程、部署、前端构建、协作图）
- [docs/QUESTIONS.md](docs/QUESTIONS.md)：待定问题
- [docs/coding_agents/](docs/coding_agents/README.md)：pi、claude、codex 各支持什么（MCP、skill、局限与注意事项）
- [AGENTS.md](AGENTS.md)：参与开发的约定（提交前跑 `make check`）

## 许可证

待定。
