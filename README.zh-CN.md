<p align="center">
  <img alt="crew：Coding agent hired as staff（档案、记忆、协作图、派活、验收），下方是工作区截图：协作图旁边是两个 agent 终端" src="docs/img/banner.jpg">
</p>

<p align="center">
  <a href="README.md">English</a> | 简体中文
</p>

**把你已经在用的 coding agents 组成一支团队。**

在 crew 里，让 Commander 把一个需求拆给 pi、Claude Code 或 Codex。各自在独立终端和 Git worktree 里工作，沿汇报树交回结果。打开协作图，就能看到谁在做什么。员工的档案和项目记忆会留到下一次。

[下载 crew](https://github.com/singlebase-us/crew/releases) · [快速开始](#快速开始)

例如，让一个 Claude Code 员工在独立 worktree 修 bug，再让 Codex 员工评审。打开协作图看任务交给了谁。结果回到 Commander 手上，由它验收。

## 安装

在 [GitHub Releases](https://github.com/singlebase-us/crew/releases) 查看下载。

需要 herdr-core 的 `hc` 和至少一个 agent（pi / Claude Code / Codex）。crew app 找不到 `hc` 时会提示安装。

```bash
# Linux CLI
curl -fsSL https://github.com/singlebase-us/crew/releases/latest/download/install.sh | sh
```

```powershell
# Windows app（包含 CLI）
powershell -ExecutionPolicy Bypass -c "irm https://github.com/singlebase-us/crew/releases/latest/download/install.ps1 | iex"
```

安装后可在 app 中更新，或运行 `crew update`。[源码构建说明](docs/faq.md#安装细节)

### 安装 teamup skill

在 Commander 运行的 Windows 或 WSL 环境中执行以下命令，并选择对应的 agent。teamup 提供拆任务、派活和验收的工作流程。

```bash
npx skills add singlebase-us/crew --skill teamup --global
```

重启 agent 后，在可用 skill 列表中确认有 `teamup`，然后让 Commander 使用它。

## 快速开始

1. 在 crew app 里按 <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>T</kbd> 打开一个新终端；
2. `cd` 到你的工作目录；
3. 输入 `crew` 打开员工选择器，选 **commander**，回车。

这样就启动了你的第一个员工。之后把要做的事直接告诉它，由它拆任务、派活、验收。

## 主要功能

- **持久团队**：为 pi、Claude Code 或 Codex 配置岗位、模型、skill 和 MCP。员工换 agent 时仍保留档案与记忆。
- **派活与验收**：Commander 在独立终端派活，可以为任务指定 Git worktree。员工沿汇报树回报，Commander 验收结果。
- **协作图**：查看谁向谁汇报、谁在岗、各自在做什么。
- **项目记忆**：员工跨会话保留工作约定，项目专属记忆只在对应项目加载。
- **桌面工作区**：用标签页和分屏并排查看 agent 终端、员工档案、记忆与协作图。

<img alt="crew 的员工档案页面" src="docs/img/profile.jpg">

## 文档

- [常见问题](docs/faq.md)：和只用 `hc` 比多了什么、crew 不做什么、安装细节
- [agent 手册](docs/coding_agents/README.md)：pi、claude、codex 各自能用什么
- [开发约定](AGENTS.md)

## 许可证

[MIT](LICENSE)
