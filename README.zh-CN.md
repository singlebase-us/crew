<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/img/hero-dark.png">
    <img alt="crew 的员工页：左边是员工列表，右边是一名员工的档案" src="docs/img/hero-light.png">
  </picture>
</p>

<p align="center">
  <a href="README.md">English</a> | 简体中文
</p>

crew 把 herdr<!-- 链接：herdr 公开地址待用户提供 --> 起的 coding agent 变成员工：每人有档案和记忆，换了会话、换了 agent 都还在。

一个程序，数据是 `~/.crew` 下的普通文件；项目仓库里只有被 `.gitignore` 忽略的 `.crew/`，放 git worktree。

所有事都在这三个地方做：

- **网页**，给你：看员工，改档案和记忆，招聘、删除员工，看谁在给谁干活；
- **`crew` 命令和 `crew mcp`**，给 agent：派活、接回，员工在这里读写自己的记忆；
- **`hc`**，管终端：crew 经它起员工，等待、发消息、读屏照常用 `hc`。

## 安装

> [!TIP]
> **直接告诉你的 agent：** *「照 README 从源码装好 crew，再跑一下 `crew --version`。」*

还没有发布页，从源码装。需要 herdr-core 的 `hc`（已在 0.1.21 / 0.1.22 上验证）、pi / claude / codex 至少一个，以及 Rust ≥ 1.89、Node ≥ 22.12、pnpm 10。

```bash
make web                 # 构建内嵌网页，生成 web/dist/
cargo install --path .   # 装到 ~/.cargo/bin/crew
crew --version           # crew 0.0.1
```

只想构建、不安装：`make release`，产物在 `target/release/crew`。

### Windows 安装包

在 Linux 或 WSL 里交叉编译，前置条件见[安装细节](docs/faq.md#安装细节)：

```bash
make desktop-installer   # 产出 target/installer/crew-<版本>-x64-setup.exe
make install             # 只在 WSL 里：装到本机 Linux 和本机 Windows（只装一边用 make install-linux / make install-windows）
```

装好后是一个桌面窗口，启动时选「本机」或某个 WSL 发行版。

## 第一个员工

> [!TIP]
> **直接告诉你的 agent：** *「招一个叫 reviewer 的代码评审员工，用 pi。」*

想先试用、不动 `~/.crew`，就先 `export CREW_HOME=$(mktemp -d)`。

```bash
crew hire reviewer --agent pi --title 代码评审
crew staff               # reviewer  代码评审  pi  global  0
```

- **档案**：`~/.crew/staff/reviewer/` 下，`profile.toml` 写用哪个 agent、模型、skill，`PROFILE.md` 写岗位说明。网页上也能改。
- **在哪能用**：`--scope project --project <路径>` 让员工只在某些项目出现；`crew staff` 只列当前目录能用的员工。
- **固定 skill 和 MCP**：`--skill`、`--mcp` 加在 agent 自己的之外，每次上岗都带上。三家 agent 的差别见 [agent 手册](docs/coding_agents/README.md)。

## 派活与接回

> [!TIP]
> **直接告诉你的 agent：** *「让 reviewer 评审这个分支，做完回报给我。」* 重启之后：*「把停掉的员工都接回来。」*

```bash
crew run reviewer --task task.md --dry-run   # 只打印完整的 hc 命令和系统提示，不启动
crew run reviewer --task task.md             # 在新的 hc 终端里上岗，任务文件全文作首条消息
crew run reviewer                            # 不带 --task：在当前终端开交互会话
crew revive                                  # 列出重启后停掉的员工；加 --all 全部接回
```

- **回报**：回报规则已写进系统提示，默认回给派活的终端，`--report-to` 可改。
- **找得到**：实例名默认是 `<员工>-<仓库>`，重名自动去重；终端带员工标签，`hc ls --label crew.staff=reviewer` 就能找到。
- **worktree**：`--cwd <目录>` 在别的目录上岗；同一仓库的 worktree 共用项目记忆。crew 自己的约定是放在项目根的 `.crew/worktrees/<slug>`（被项目的 `.gitignore` 忽略），命名与流程见 [AGENTS.md](AGENTS.md) 的「Git · worktree」。
- **重启之后**：`crew revive` 按原员工、原目录、原实例名重新起 agent，系统提示按最新的档案和记忆重算，再接回原会话。

## 记忆

> [!TIP]
> **直接告诉你的 agent：** *「把这条记进你的记忆：测试要断言完整 argv。」*

记忆由员工自己写，下次上岗时自动带上。

```bash
crew mem reviewer add "测试要断言完整 argv" --project .
crew mem reviewer list
```

- **按项目带上**：带 `--project` 的记忆只在那个项目注入，其他的到哪都带。
- **有把关**：条数和字数有上限，含凭据就拒写；每次改动都记日志，`crew mem reviewer undo` 撤销上一次。
- **换 agent 也不丢**：员工换了 agent，带的还是同一份档案和记忆。
- **pi 用命令，claude 和 codex 用 MCP**：上岗时 crew 替它们注册好 `crew mcp`，只对这次会话生效。

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/img/memory-dark.png">
  <img alt="员工的记忆页：顶部是新增记忆的输入框和用量，下面一条条记忆标着来源和日期" src="docs/img/memory-light.png">
</picture>

## 网页与协作图

> [!TIP]
> **直接打开桌面 app：** 从开始菜单 / 应用菜单里打开 **crew**。`crew serve` 是它的后台，用浏览器自己打开页面只算调试用法。

```bash
crew serve               # 桌面 app 的后台；打印带 token 的 http://127.0.0.1:7878/?token=…，默认不打开浏览器
```

- **桌面 app 是主入口**：`crew serve` 是它的后台，网页只给桌面外壳的 WebView 用；默认不打开浏览器，想用浏览器看一眼时加 `--open`，属于调试用法。

- **员工页**：档案、记忆、日志都能直接改；招聘、删除员工、数据目录的问题也在这里。
- **协作图**：按员工名画出谁起了谁、各自在忙还是闲、谁给谁发了消息、刚调了什么工具。只读 agent 的会话文件，不取正文。
- **只给本机**：只绑 127.0.0.1，每个请求都要 token；在前台运行，Ctrl-C 退出。
- **网页不派活**：不起终端、不发消息，这些仍走 `crew run` 和 `hc`。

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/img/flow-dark.png">
  <img alt="协作图：Commander 下面挂着几名员工，正在干活的那条路径高亮，节点上标着状态" src="docs/img/flow-light.png">
</picture>

## 命令

| 命令 | 做什么 |
|---|---|
| `crew hire <名字>` | 新建员工；`--agent`、`--title`、`--scope`、`--skill` 等写进档案，`--from <目录>` 导入 |
| `crew staff [名字]` | 列出当前目录能用的员工，或查看一个 |
| `crew run <员工>` | 上岗；`--task <文件>` 派活到新的 hc 终端，`--dry-run` 只打印 |
| `crew revive [实例名…]` | 列出重启后停掉的员工；给实例名或 `--all` 就接回 |
| `crew mem <员工> …` | 记忆：`list`、`search`、`add`、`update`、`retire`、`undo`、`log` |
| `crew agents` | 支持的 agent、本机找没找到、各自能做什么 |
| `crew lint` | 检查数据目录 |
| `crew mcp` | 以某个员工的身份提供 stdio MCP；上岗时自动注册，不用手动跑 |
| `crew serve` | 桌面 app 的后台网页；`--port` 换端口，默认不打开浏览器（`--open` 手动打开，调试用） |

参数全文看 `crew <命令> --help`。列表和查看类命令都支持 `--json`。退出码：`0` 成功，`1` 校验失败或拒绝，`2` 用法错误，`3` 外部命令失败。

## 小而快

| | |
|---|---|
| 程序 | 5.7 MiB，网页编在里面 |
| `crew staff`（20 名员工，每人 10 条记忆） | 2 ms |
| `crew serve` 启动到打印地址 | 5 ms |
| `crew serve` 内存 | 空闲 4.4 MB，打开网页、处理约 60 个请求后 6.7 MB |

在 Intel i7-14650HX 笔记本的 WSL2 里测，`make release` 构建，2026-11-26。

## 文档

- [常见问题](docs/faq.md)：和只用 `hc` 比多了什么、crew 不做什么、安装细节
- [agent 手册](docs/coding_agents/README.md)：pi、claude、codex 各自能用什么
- [和其他工具的对照](docs/comparison.md)
- [设计决定](docs/DESIGN.md)、[模块与验收](docs/PLAN.md)、[架构图](docs/arch/)、[待定问题](docs/QUESTIONS.md)
- [开发约定](AGENTS.md)

## 许可证

待定。
