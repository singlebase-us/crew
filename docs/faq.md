# crew 常见问题

crew 是 herdr 的团队层，入门见 [README](../README.zh-CN.md)。本页放 README 里放不下的背景：和只用 `hc` 比多了什么、crew 不做什么、它怎么工作、安装细节、命令参数和常见问题。

## crew 多做了什么

- **`crew run` 起的是员工，不是裸进程**：和 `hc run` 一样是在新的 hc 终端里起 agent，但起来的是有档案、可用范围和固定 skill 的员工，回报规则写进系统提示，终端带上员工标签。
- **记忆和交接按项目跟着员工走，重启也接得回**：员工自己写的记忆按当前项目过滤后注入，每个「员工 × 项目」一份交接，下次在这个项目上岗时自动带上；机器或 WSL 重启后，`crew revive` 重新起 agent 并接回原会话（`hc keep` 只会换上一个 shell，见[下表](#为什么需要-crew)最后一行）。
- **记忆由员工自己写，crew 负责把关**：条数和字数有上限（[DESIGN 第 8 条](DESIGN.md#决定)），含凭据就拒写，每次改动都记日志，可以撤销。把关只防误操作，不是沙箱（员工和 crew 是同一个系统用户）。
- **协作图**：在网页上按员工名看父子关系、状态、谁给谁 `hc send` 了、刚调了什么工具。只读 agent 的会话文件，不取任何正文。
- **纯文件，项目零侵入**：员工数据都在 `~/.crew`（TOML + Markdown），可以直接读、diff、备份；项目仓库里不放任何文件。
- **一个二进制，没有常驻服务**：CLI、stdio MCP、本机网页都在同一个 `crew` 里，网页资源编进二进制；`crew serve` 在前台跑，Ctrl-C 就退出。
- **人用网页，agent 用 CLI 和 MCP**：在网页上看、改档案、记忆、交接，招聘、归档；agent 通过 `crew` 命令或 `crew mcp` 读写自己的记忆。网页只绑 127.0.0.1，并且要带 token。

## 为什么需要 crew

`hc` 让 agent 在不会断的终端里跑、能等、能发消息、能远程，crew 不重复这些。只用 `hc` 时缺的是「人」这一层：

| 只用 `hc` 时 | 加上 crew |
|---|---|
| `hc run --bg claude` 起的是一个程序；`hc templates` 能给每个角色写一份模板（`~/.config/herdr-core/templates/<name>.md`，一个名字一份），但模板是全局静态文件：不分项目、不随用随长、不带记忆和上次的交接、不写员工标签，也不能接回会话 | `crew hire` 建员工：`profile.toml` 写用哪个 agent、模型、skill、在哪些项目可用，`PROFILE.md` 写岗位档案。`crew run` 起的终端带上 `crew.staff`、`crew.project` 标签，`hc ls --label crew.staff=reviewer` 就能找到它 |
| 每个新会话都从零开始，踩过的坑、项目约定得再交代一遍 | 员工自己用 `crew mem <staff> add`（或 `crew mcp`）写记忆，下次 `crew run` 按当前项目过滤后注入系统提示。写入时有条数和字数上限，含凭据就拒写，每次改动记日志，可以 `crew mem <staff> undo` |
| 换个项目、换个 agent，或者隔天再开，上次做到哪只在旧终端的滚动区里 | 每个「员工 × 项目」一份交接（`crew handoff <staff> --from <文件>`），下次在这个项目上岗时自动带上；员工换 agent 时，带的还是同一份档案、记忆和交接 |
| 每次派活都要在任务里手写「做完 `hc send $HC_TERMINAL_ID` 回报」 | `crew run <staff> --task task.md`：任务全文作首条消息，回报规则和格式已写进系统提示，默认回给 `$HC_TERMINAL_ID`；实例名默认是 `<员工>-<仓库>`，自动去重 |
| `hc ls` / `hc get` 能看到父子关系和状态；谁给谁发了消息、刚调了什么工具，只留在各 agent 的会话文件里 | `crew serve` 的协作图：按员工名画父子和状态，从会话文件里读出 `hc send` 连线和工具名，**不取任何正文**；没走 `crew run` 的 agent 标成「非 crew 启动」 |
| 机器或 WSL 重启后：开了 `hc keep` 的终端保住了，但丢失的程序换成一个 shell，不重跑原来的 agent；没开 keep 的终端记为 `stopped_by_restart`。两种情况下 agent 都要自己重新起、自己找回会话 resume | `crew revive`：找出 hc 记为 `stopped_by_restart` 的员工终端，按原员工、原目录、原实例名重新起 agent，系统提示按最新的档案、记忆、交接重算，并接回原会话（`crew run` 起的终端不开 keep） |

### crew 不做什么（交给 `hc`）

- **起终端、等待、发消息、读屏、远程机器**：都用 `hc`。crew 的网页不派活、不读屏、不发消息。
- **沙箱**：把关只防误操作；员工和 crew 是同一个系统用户，绕过 CLI 直接改文件拦不住。
- **常驻服务、云端、账号**：`crew serve` 在前台运行，只绑 127.0.0.1。
- **自动从会话里抓记忆**：记忆由员工显式写，少而准、每条可追溯可撤销。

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
- 三个入口共用一套库：人用网页，pi 员工用命令行，claude / codex 员工用 `crew mcp`（stdio）。详见 [DESIGN.md](DESIGN.md)。

## 安装细节

| 依赖 | 用途 |
|---|---|
| herdr-core 的 `hc` | crew 派活和接回都经它：`crew run --task`、`crew revive`，网页上的在岗实例、协作图和归档。没有它时只能招聘、改记忆与交接、在当前终端开交互会话（`crew run` 不带 `--task`）。已在 hc 0.1.21 / 0.1.22 上验证 |
| pi / claude / codex 至少一个 | 员工实际运行的 coding agent（`crew agents` 查看是否找到） |
| Rust ≥ 1.89 | 编译 `crew` |
| Node ≥ 22.12、pnpm 10 | 构建内嵌网页（产物不入库，编译前必须先有） |

- 没先跑 `make web` 时，cargo 会在 `build.rs` 阶段报「缺少前端产物」并提示先跑它。
- 装好后 `crew --version` 应打印 `crew 0.0.1`；不是的话，PATH 上先找到的是另一个同名程序，把 `~/.cargo/bin` 放到它前面，或用绝对路径调用。
- Windows 安装包：在 Linux / WSL 里交叉编译，需要 `mingw-w64` 和 `rustup target add x86_64-pc-windows-gnu`；没装 NSIS 时脚本用 `apt-get download` 取到 `target/tools/nsis`，不需要 sudo。
- 安装包按用户安装到 `%LOCALAPPDATA%\Programs\crew\`，带桌面外壳和同版本的 `crew.exe`；启动时选「本机」或某个 WSL 发行版（WSL 里的 crew 需要自己装）。原生 Windows 的数据在 `%USERPROFILE%\.crew`，和 WSL 里的 `~/.crew` 是两份。见 [arch/03-deploy.md](arch/03-deploy.md)。
- `crew serve` 只监听 127.0.0.1，前台运行，Ctrl-C 退出。之后编辑档案、记忆、交接，招聘和归档都可以在网页上做；派活、发消息仍走 `crew run` 和 `hc`。
- 平台：macOS 走与 Linux 相同的 unix 代码路径，还没在 Mac 上实测。agent 的差异由 `crew agents` 列出（例如 codex 不支持按会话追加 skill），详见 [coding_agents/](coding_agents/README.md)。

## 命令的常用参数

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

退出码 `3` 指外部命令（hc、git、agent）失败。

## 其他问题

**`hc templates` 已经能定义 reviewer 这样的角色了，为什么还要 crew？**
模板按名字各一份，但都是全局静态文件，不分项目、不随用随长。crew 的员工另外有自己的记忆（按项目过滤）、每个项目一份交接，有可用范围和固定 skill，终端上还有身份标签，重启后能被 `crew revive` 接回原会话。非 agent 的任务（跑测试、起服务）照常用 `hc run`；agent 员工一律经 `crew run`。

**为什么不直接在 AGENTS.md 里写给 agent 看？**
AGENTS.md 是项目里一份所有 agent 共读的文件，适合写项目约定；crew 管的是 AGENTS.md 不管的三件事：
1. 记忆归某个员工，条目可限定到项目，上岗时只注入不限项目的条目和本项目的条目（`crew mem <staff> list` 默认就只列这些）；
2. 写入时有条数和字数上限，含凭据就拒写，每次改动记日志、可以 `crew mem <staff> undo`；
3. 每个「员工 × 项目」一份交接，下次上岗自动带上；重启后 `crew revive` 接回原会话。

crew 不往项目里写任何文件，项目自己的 AGENTS.md 照常由 agent 读。

**和 firstmate 有什么区别？**
按 firstmate 的 README（2026-11-25 快照，未实测）：firstmate 派出去的是任务，每个任务一个一次性 worktree，交付 PR、本地合并或调研报告；crew 派出去的是员工，任务结束后员工还在，下次带着这个项目的记忆和上次的交接上岗。firstmate 也有可选的常驻 secondmates 和自己的记忆治理，细节见附录。herdr 生态里其他工具的对照见 [comparison.md](comparison.md#herdr-生态内)。

**和 OpenRig、claude-mem 这类不在 herdr 上的编排或记忆工具呢？**
见 [comparison.md](comparison.md#herdr-生态之外)（按各产品 README 整理，未实测）。

**记忆层工具会自动记，crew 要员工自己写，不是倒退吗？**
是取舍。自动捕获量大，也更容易堆成噪音；crew 只收员工主动写的、有上限的条目，每次改动都能追溯和撤销。和自动捕获类工具一起用的情况没有实测过。

**把 agent 叫「员工」是不是拟人化？**
「员工」只是数据单位：`~/.crew/staff/<name>/` 下的几个文件。上面说的都是能检查的东西：上限、日志、撤销、文件。
