<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/img/hero-dark.png">
    <img alt="crew 的员工页：左边是员工列表，右边是一名员工的档案" src="docs/img/hero-light.png">
  </picture>
</p>


<p align="center">
  <a href="README.md">English</a> | 简体中文
</p>

**crew app 是一个 Agentic IDE**：一个桌面窗口，标签页加分屏的工作区里开终端、员工档案与记忆、协作图和设置，coding agent 和你自己的 shell 并排干活。

**`crew` 是 coding agent 团队编排器**：招聘员工（档案、记忆、固定的 skill 与 MCP），把任务派给 pi / claude / codex，按汇报树和通信规则组织它们，验收它们的报告；终端交给 herdr<!-- 链接：herdr 公开地址待用户提供 --> 的 `hc` 来跑。

一个程序，数据是 `~/.crew` 下的普通文件；项目仓库里只有被 `.gitignore` 忽略的 `.crew/`，放 git worktree。

三处入口：

- **crew app**，给你：工作区里看终端和员工、改档案和记忆、招聘和删除员工，在协作图上看谁向谁汇报、谁在干什么；
- **`crew` 命令和 `crew mcp`**，给 agent：派活、接回、验收，员工经 MCP 读写自己的记忆、更新自己「在干什么」；
- **`hc`**，管终端：crew 经它起员工，等待、发消息、读屏照常用 `hc`。

## 安装

> [!TIP]
> **直接告诉你的 agent：** *「照 README 从源码装好 crew，再跑一下 `crew --version`。」*

还没有发布页，从源码装。需要 herdr-core 的 `hc`（已在 0.1.21 / 0.1.22 上验证）、pi / claude / codex 至少一个，以及 Rust ≥ 1.89；要构建 crew app 还需要 Node ≥ 22.12、pnpm 10。crew app 找不到 `hc` 时会提示安装。

```bash
make install-linux       # 装到 ~/.cargo/bin/crew（release），并打印 crew --version
crew --version           # crew 0.0.1
```

只想构建、不安装：`make release`，产物在 cargo 的 target 目录下 `release/crew`。命令行本身不需要 Node。

### crew app（Windows 安装包）

在 Linux 或 WSL 里交叉编译，前置条件见[安装细节](docs/faq.md#安装细节)：

```bash
make desktop-installer   # 产出 <cargo 的 target 目录>/installer/crew-<版本>-x64-setup.exe
make install             # 只在 WSL 里：装到本机 Linux 和本机 Windows（只装一边用 make install-linux / make install-windows）
```

装好后从开始菜单打开 **crew**，第一次启动选「本机」或某个 WSL 发行版；之后直接进工作区。app 在后台自己启动 `crew serve --stdio`，页面只经 app 和它说话，不开端口、不用浏览器。

## 快速开始

1. 在 crew app 里按 <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>T</kbd> 打开一个新终端；
2. `cd` 到你的工作目录；
3. 输入 `crew` 打开员工选择器，选 **commander**，回车。

这样就启动了你的第一个员工。之后把要做的事直接告诉它，由它拆任务、派活、验收。

## 第一个员工

> [!TIP]
> **直接告诉你的 agent：** *「招一个叫 reviewer 的代码评审员工，用 pi。」*

想先试用、不动 `~/.crew`，就先 `export CREW_HOME=$(mktemp -d)`。

```bash
crew hire reviewer --agent pi --title 代码评审
crew staff               # reviewer  代码评审  pi  global  0
```

- **档案**：`~/.crew/staff/reviewer/` 下，`profile.toml` 写用哪个 agent、模型、推理强度、skill，`PROFILE.md` 写岗位说明。app 的员工页上也能改。
- **在哪能用**：`--scope project --project <路径>` 让员工只在某些项目出现；`crew staff` 只列当前目录能用的员工。
- **固定 skill 和 MCP**：`--skill`、`--mcp` 加在 agent 自己的之外，每次上岗都带上。三家 agent 的差别见 [agent 手册](docs/coding_agents/README.md)。
- **Commander**：`--template commander` 招一个 `role = "commander"` 的员工，由它按 teamup 手册（`skills/teamup/`）拆任务、派活、验收。

## 派活、汇报与验收

> [!TIP]
> **直接告诉你的 agent：** *「让 reviewer 评审这个分支，做完回报给我。」* 重启之后：*「把停掉的员工都接回来。」*

```bash
crew dispatch reviewer --task task.md --dry-run   # 只打印完整的 hc 命令和系统提示，不启动
crew dispatch reviewer --task task.md             # 在新的 hc 终端里上岗，任务文件全文作首条消息
crew run reviewer                                 # 在当前终端开交互会话（员工名之后的参数原样交给 agent）
crew brief                                        # 在岗员工：状态、在干什么、向谁汇报、任务与报告
crew accept <地址> --report report.md             # 验收：读报告首部，给终端打结论标签
crew revive                                       # 列出重启后停掉的员工；加 --all 全部接回
```

- **汇报树**：派活时记下向谁汇报（`--report-to`，默认是派活人；派活人是 Commander 时记成 `^commander`，换了会话也找得到），协作图按它连线。`crew report-to` 改汇报对象，`--liaison` 指定本任务可以直连的同级。
- **通信规则**：写进系统提示的规程——任务向下、报告向上，平级只经对接人，评审意见报给评审者的汇报对象。
- **在干什么**：每个实例一句话（默认取任务标题），员工经 MCP `crew_doing` 更新自己的，app 左栏和 `crew brief` 都显示。
- **找得到**：实例名默认是 `<员工>-<仓库>`，重名自动去重；终端带员工标签，`hc ls --label crew.staff=reviewer` 就能找到。
- **worktree**：`--cwd <目录>` 在别的目录上岗；同一仓库的 worktree 共用项目记忆。crew 自己的约定是放在项目根的 `.crew/worktrees/<slug>`（被项目的 `.gitignore` 忽略），命名与流程见 [AGENTS.md](AGENTS.md) 的「Git · worktree」。
- **重启之后**：`crew revive` 按原员工、原目录、原实例名重新起 agent，系统提示按最新的档案和记忆重算，再接回原会话。

## 记忆

> [!TIP]
> **直接告诉你的 agent：** *「把这条记进你的记忆：测试要断言完整 argv。」*

记忆由员工自己写，下次上岗时自动带上。

```bash
crew mem reviewer add "测试要断言完整 argv" --title "写测试时：断言完整 argv" --project .
crew mem reviewer list
```

- **按项目带上**：带 `--project` 的记忆只在那个项目注入，其他的到哪都带。
- **有把关**：条数和字数有上限，含凭据就拒写，和已有条目太像时要确认；每次改动都记日志，`crew mem reviewer undo` 撤销上一次。
- **换 agent 也不丢**：员工换了 agent，带的还是同一份档案和记忆。
- **员工经 MCP 写**：上岗时 crew 替 pi、claude、codex 注册好 `crew mcp`，只对这次会话生效；员工会话里的 `crew` 命令只读。

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/img/memory-dark.png">
  <img alt="员工的记忆页：顶部是新增记忆的输入框和用量，下面一条条记忆标着来源和日期" src="docs/img/memory-light.png">
</picture>

## crew app

> [!TIP]
> 从开始菜单 / 应用菜单里打开 **crew**。

- **工作区**：标签页加分屏，像 IDE 一样把终端、员工页、协作图、设置摆在一起；单击开预览标签，双击固定；布局按项目记住。
- **终端**：左栏点在岗实例或 Shell 就在标签页里打开它的 hc 终端；`Ctrl+Shift+T` 或「+」新开 shell，右键菜单复制、粘贴、全选、清屏。
- **员工页**：档案、记忆、日志、`profile.toml` 都能直接改；招聘、改名、删除员工和数据目录的 lint 问题也在这里。
- **协作图**：按汇报树连线，节点上标状态和在干什么，正在干活的路径高亮。只读 agent 的会话文件，不取正文。
- **设置**：界面语言与主题、界面字体与缩放、终端字体与配色、运行位置（本机 / WSL 发行版）。

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/img/flow-dark.png">
  <img alt="协作图：Commander 下面挂着几名员工，正在干活的那条路径高亮，节点上标着状态" src="docs/img/flow-light.png">
</picture>

## 命令

| 命令 | 做什么 |
|---|---|
| `crew hire <名字>` | 新建员工；`--agent`、`--title`、`--scope`、`--skill`、`--template` 等写进档案，`--from <目录>` 导入 |
| `crew staff [名字]` | 列出当前目录能用的员工，或查看一个 |
| `crew rename <旧名> <新名>` / `crew delete <名字>` | 员工改名 / 删除 |
| `crew dispatch <员工> --task <文件>` | 派活到新的 hc 终端；`--report-to`、`--liaison`、`--doing`、`--cwd`、`--name`、`--dry-run` |
| `crew run <员工> [参数…]` | 在当前终端开交互会话，员工名之后的参数原样交给 agent |
| `crew brief` | 在岗员工一览；`--all` 列全部 |
| `crew accept <地址> --report <文件>` | 验收报告，给终端打结论标签 |
| `crew report-to <实例> <目标>` / `crew doing <实例> <文本>` | 改汇报对象（并通知它）/ 改「在干什么」 |
| `crew revive [实例名…]` | 列出重启后停掉的员工；给实例名或 `--all` 就接回 |
| `crew mem <员工> …` | 记忆：`list`、`search`、`show`、`add`、`update`、`retire`、`undo`、`log` |
| `crew agents` | 支持的 agent、本机找没找到、各自能做什么 |
| `crew lint` | 检查数据目录 |
| `crew prompt` | 直接 `pi --commander` 用的预渲染提示 |
| `crew mcp` | 以某个员工的身份提供 stdio MCP；上岗时自动注册，不用手动跑 |

`crew serve` 是 crew app 的后台，由 app 启动，不在 `crew --help` 里列出。参数全文看 `crew <命令> --help`。列表和查看类命令都支持 `--json`。退出码：`0` 成功，`1` 校验失败或拒绝，`2` 用法错误，`3` 外部命令失败。

## 小而快

| | |
|---|---|
| 程序 | 6.1 MiB（`make release`，2026-12-03；界面打在 crew app 里，不在这个程序里） |
| `crew staff`（20 名员工，每人 10 条记忆） | 2 ms（2026-11-26） |

在 Intel i7-14650HX 笔记本的 WSL2 里测。

## 文档

- [常见问题](docs/faq.md)：和只用 `hc` 比多了什么、crew 不做什么、安装细节
- [agent 手册](docs/coding_agents/README.md)：pi、claude、codex 各自能用什么
- [和其他工具的对照](docs/comparison.md)
- [设计决定](docs/DESIGN.md)、[模块与验收](docs/PLAN.md)、[架构图](docs/arch/)、[待定问题](docs/QUESTIONS.md)
- [开发约定](AGENTS.md)

## 许可证

待定。
