<!-- i18n: source=README.zh-CN.md source-sha256=a468aecab77f source-commit=db91e15 -->
<p align="center">
  <img alt="crew: coding agents as staff, with profiles, memory, a flow graph, dispatch and review, above a workspace screenshot" src="docs/img/banner.jpg">
</p>

<p align="center">
  English | <a href="README.zh-CN.md">简体中文</a>
</p>

**Turn the coding agents you already use into a team.**

Give Commander a task to split across pi, Claude Code, or Codex. Agents work in separate terminals and Git worktrees, then report back for review. The team graph shows who is doing what. Staff keep their profiles and project memory for the next session.

[Download crew](https://github.com/singlebase-us/crew/releases) · [Quick start](#quick-start)

For example, have a Claude Code staff member fix a bug in a separate worktree, then ask a Codex staff member to review the change. Follow the handoff in the team graph. The result goes back to Commander for acceptance.

## Install

Find downloads on [GitHub Releases](https://github.com/singlebase-us/crew/releases).

You need herdr-core's `hc` and at least one agent (pi / Claude Code / Codex). If the crew app cannot find `hc`, it offers to install it.

```bash
# Linux CLI
curl -fsSL https://github.com/singlebase-us/crew/releases/latest/download/install.sh | sh
```

```powershell
# Windows app (includes the CLI)
powershell -ExecutionPolicy Bypass -c "irm https://github.com/singlebase-us/crew/releases/latest/download/install.ps1 | iex"
```

Update from the app or run `crew update`. [Build from source](docs/faq.md#安装细节) (Chinese)

### Install the teamup skill

Run this in the Windows or WSL environment where Commander runs and select its agent. Teamup gives Commander the workflow for splitting work, assigning tasks, and accepting reports.

```bash
npx skills add singlebase-us/crew --skill teamup --global
```

Restart the agent, check that `teamup` appears in its available skills, and ask Commander to use it.

## Quick start

1. In the crew app, press <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>T</kbd> to open a new terminal;
2. `cd` to your working directory;
3. Type `crew` to open the staff picker, choose **commander** and press Enter.

That starts your first staff member. From then on, tell it what you want done: it splits the work, assigns it and accepts it.

## Features

- **Persistent teams**: Configure roles, models, skills, and MCP servers for pi, Claude Code, or Codex. Staff keep their profiles and memory when switching agents.
- **Task dispatch and review**: Commander assigns work in separate terminals and can point a task at a Git worktree. Staff report through the team hierarchy, and Commander reviews the results.
- **Team graph**: See who reports to whom, who is on duty, and what each person is working on.
- **Project memory**: Staff carry working agreements across sessions. Project-specific memories load only for that project.
- **Desktop workspace**: Use tabs and split panes to view agent terminals, staff profiles, memory, and the team graph side by side.

<img alt="Staff profile in the crew desktop app" src="docs/img/profile.jpg">

## Documentation

- [FAQ](docs/faq.md) (Chinese): what crew adds over plain `hc`, what crew does not do, and install details
- [Agent handbook](docs/coding_agents/README.md) (Chinese): what pi, claude and codex can each do
- [Development conventions](AGENTS.md) (Chinese)

## License

[MIT](LICENSE)
