<p align="center">
  <a href="README.md">English</a> | 简体中文
</p>

<p align="center">
  <strong>给 coding agent 团队用的 IDE。</strong><br>
  把 Claude Code、Codex 和 pi 组成一支团队：派活，看清谁在做什么，验收交回的结果。
</p>

<p align="center">
  <a href="#安装">安装</a> · <a href="#快速开始">快速开始</a> · <a href="#它是怎么工作的">它是怎么工作的</a> · <a href="#常见问题">常见问题</a>
</p>

<p align="center">
  <a href="https://github.com/singlebase-us/crew/releases"><img alt="最新发布" src="https://img.shields.io/github/v/release/singlebase-us/crew?label=release&labelColor=333333&color=666666&style=flat-square"></a>
  <a href="LICENSE"><img alt="许可证：MIT" src="https://img.shields.io/github/license/singlebase-us/crew?label=license&labelColor=333333&color=666666&style=flat-square"></a>
  <img alt="平台：Windows 与 Linux" src="https://img.shields.io/badge/platform-Windows%20%7C%20Linux-666666?style=flat-square&labelColor=333333">
</p>

<p align="center">
  <img alt="演示：Commander 把任务派给两个员工，他们在独立终端和 Git worktree 里工作；协作图显示谁向谁汇报、谁在做什么；报告交回 Commander 验收" src="docs/img/demo-zh.gif">
</p>

*一次真实派活：派活 → 回报 → 验收。*

**开了五个 agent 终端，谁在改哪个分支？**

同时开几个 agent 不难。难的是过十分钟还知道：谁在改哪个分支、谁该向谁回报、上次定好的项目约定下次开工谁还记得。crew 给每个 agent 一个员工身份：独立终端、独立 Git worktree、档案、项目记忆，还有一张实时更新的协作图。

- **看清谁在做什么**：协作图显示谁向谁汇报、谁在岗、每个人在做什么；状态来自 hc，连线来自会话文件里的消息往来和工具名，不读对话正文。
- **派活有边界**：每个任务在独立终端里跑，可以指定 Git worktree；汇报关系记在终端标签上，任务向下、报告向上。
- **结果有人验收**：员工做完沿汇报树回报，Commander 用 `crew accept` 验收，结论留在终端上。
- **下次开工还记得**：员工自己写项目记忆，上岗时按当前项目过滤后注入系统提示；有上限、凭据拒写、每次改动记日志、可以撤销。
- **员工是持久的**：岗位、模型、skill、MCP 都在 `~/.crew` 的纯文本档案里，换 agent 仍保留档案和记忆；机器或 WSL 重启后，`crew revive --all` 把员工接回原会话。
- **一个程序，没有常驻服务**：CLI、stdio MCP 和 crew app 的后台是同一个 `crew`；项目里只多一个被忽略的 `.crew/`，只放 Git worktree。

<p align="center">
  Linux CLI：<code>curl -fsSL https://github.com/singlebase-us/crew/releases/latest/download/install.sh | sh</code><br>
  Windows 桌面版：<code>powershell -ExecutionPolicy Bypass -c "irm https://github.com/singlebase-us/crew/releases/latest/download/install.ps1 | iex"</code>
</p>

## 安装

1. 安装 crew。Windows 桌面版（包含 CLI）：

   ```powershell
   powershell -ExecutionPolicy Bypass -c "irm https://github.com/singlebase-us/crew/releases/latest/download/install.ps1 | iex"
   ```

   在 app 里选在 WSL 中运行时，还要在那个 WSL 发行版里执行下面的 Linux 命令装一次 CLI。

   Linux CLI：

   ```bash
   curl -fsSL https://github.com/singlebase-us/crew/releases/latest/download/install.sh | sh
   ```

2. 安装 teamup skill。在 Commander 运行的 Windows 或 WSL 环境中执行，并选择对应的 agent：

   ```bash
   npx skills add singlebase-us/crew --skill teamup --global
   ```

   重启 agent，确认可用 skill 列表里有 `teamup`，然后让 Commander 使用它。

<details>
<summary>依赖、平台与其他安装方式</summary>

- 需要 [herdr-core](https://herdr.dev/core/) 的 `hc` 和至少一个 agent（pi / Claude Code / Codex）；crew app 找不到 `hc` 时会提示安装。`crew agents` 列出支持的 agent、各自能力和是否找到。
- 平台：Windows 有桌面 app（包含 CLI），Linux 有 CLI；macOS 暂缺。
- 更新：在 app 里更新，或运行 `crew update`。
- 从源码构建：见 [常见问题](docs/faq.md#安装细节)。
- 所有下载都在 [GitHub Releases](https://github.com/singlebase-us/crew/releases)。

</details>

## 快速开始

第一次使用时，先新建一个 Commander：在 crew app 里点「新建 Commander」；只用 Linux CLI 时运行 `crew hire commander --agent pi --title Commander --template commander`（`--agent` 可换成 `claude` 或 `codex`）。按钮建的 Commander 用 pi；没装 pi 的话，建好后在它的档案页把 agent 改成 Claude Code 或 Codex。

1. 打开一个由 `hc` 管理的终端：在 crew app 里按 <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>T</kbd>；只用 Linux CLI 时，在一个终端里运行 `hc run --bg --name work`，再运行 `hc attach work` 进入它（<kbd>Ctrl</kbd>+<kbd>\</kbd> 离开）。普通终端里派出去的员工没有回报地址；
2. `cd` 到你的工作目录；
3. 输入 `crew` 打开员工选择器，选 **commander**，回车。

这样就启动了你的第一个员工。之后把要做的事直接告诉它，例如：

> 修一下 CSV 导出的 bug，补一个回归测试，再让人评审这次改动，最后把结果回报给我。

Commander 会拆任务、派活，并验收交回的结果。

## 它是怎么工作的

```mermaid
flowchart LR
    you["你"] -->|"任务"| c["Commander"]
    c -->|"crew dispatch"| a["Claude Code 员工"]
    c -->|"crew dispatch"| b["Codex 员工"]
    a -->|"回报"| c
    b -->|"回报"| c
    c -->|"crew accept，汇报结果"| you
```

- **Commander** 拆任务、派活、验收。员工沿汇报树回报，默认回给派活的人（`--report-to` 可改）。
- **员工**是 `~/.crew/staff/<name>/` 下的几个文件：`profile.toml`（agent、模型、skill、MCP、可用范围）、`PROFILE.md`（档案）、`memory.toml`（记忆）。`crew dispatch` 现算系统提示，用 `hc run` 在新终端里启动对应的 agent。
- **记忆**由员工经 `crew mcp` 自己写，按当前项目过滤后注入下一次上岗；条数和字数有上限，含凭据就拒写，每次改动记日志、可以撤销。
- **终端与进程交给 `hc`**：起终端、等待、发消息、读屏、远程机器都是 herdr-core 的 `hc`；crew 不重复这些，也不往项目里写 crew 自己的文件。

<p align="center">
  <img alt="crew 的员工档案页：岗位、模型、skill、MCP 与记忆" src="docs/img/profile.jpg">
</p>

*员工档案：岗位、模型、skill、MCP 和记忆都在一个页面里。*

## 常见问题

<details>
<summary>crew 和 herdr / hc 是什么关系？</summary>

crew 不替代 herdr 的 `hc`：起终端、等待、发消息、读屏、远程机器都交给 `hc`，crew 派活和 `crew revive` 也都经它。crew 补的是员工这一层：员工档案、按项目过滤的记忆、汇报树、协作图、验收。只用 `hc` 时缺什么，见 [常见问题](docs/faq.md#为什么需要-crew)。

</details>

<details>
<summary>支持哪些 agent？</summary>

pi、Claude Code 和 Codex；pi 是一等公民，Claude Code 基本对齐，Codex 尽力兼容（例如 codex 不能按会话追加 skill）。`crew agents` 列出支持的 agent、各自能力和是否找到，细节见 [agent 手册](docs/coding_agents/README.md)。

</details>

<details>
<summary>crew 会改我的仓库吗？</summary>

crew 自己的文件都在 `~/.crew`（TOML 和 Markdown）；项目根只多一个被 `.gitignore` 忽略的 `.crew/`，只放 Git worktree（没忽略时 Commander 会先把它加进 `.gitignore`）。代码改动由员工提交在各自分支上，由 Commander 验收后合并；push 前会先问你。crew 没有常驻服务、数据库或账号，crew app 关了后台就退出。

</details>

## 文档

- [常见问题](docs/faq.md)：和只用 `hc` 比多了什么、crew 不做什么、安装细节、命令参数
- [agent 手册](docs/coding_agents/README.md)：pi、claude、codex 各自能用什么
- [与其他工具的对照](docs/comparison.md)：herdr 生态内外的工具能做什么、crew 的差异在哪
- [开发约定](AGENTS.md)

## 许可证

[MIT](LICENSE)
