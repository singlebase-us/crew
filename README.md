<!-- i18n: source=README.zh-CN.md source-sha256=2579b3ddcfed source-commit=f61d74f -->
<p align="center">
  English | <a href="README.zh-CN.md">简体中文</a>
</p>

<p align="center">
  <strong>An IDE for teams of coding agents.</strong><br>
  Turn Claude Code, Codex and pi into a team: assign work, see who is doing what, and review what comes back.
</p>

<p align="center">
  <a href="#install">Install</a> · <a href="#quick-start">Quick start</a> · <a href="#how-it-works">How it works</a> · <a href="#faq">FAQ</a>
</p>

<p align="center">
  <a href="https://github.com/singlebase-us/crew/releases"><img alt="Latest release" src="https://img.shields.io/github/v/release/singlebase-us/crew?label=release&labelColor=333333&color=666666&style=flat-square"></a>
  <a href="LICENSE"><img alt="License: MIT" src="https://img.shields.io/github/license/singlebase-us/crew?label=license&labelColor=333333&color=666666&style=flat-square"></a>
  <img alt="Platforms: Windows and Linux" src="https://img.shields.io/badge/platform-Windows%20%7C%20Linux-666666?style=flat-square&labelColor=333333">
</p>

<p align="center">
  <img alt="Demo: Commander assigns a task to two staff members working in their own terminals and Git worktrees; the team flow shows who reports to whom and what each is doing; the report goes back to Commander for review" src="docs/img/demo-en.gif">
</p>

*Built-in demo scenario: assign → report back → accept.*

**You opened five agent terminals. Who is fixing which branch?**

Running several agents at once is easy. The hard part is still knowing, ten minutes later, who is editing which branch, who reports to whom, and which project agreements the next session will remember. crew gives each agent a staff identity: its own terminal and Git worktree, a profile, project memory, and a live team flow.

- **See who is doing what**: The team flow shows who reports to whom, who is on duty, and what each staff member is doing. Status comes from hc and the links come from who messaged whom in the session files; conversation text is never read.
- **Assign work with boundaries**: Every task runs in its own terminal and can target a Git worktree. Reporting lines live on the terminal labels: tasks flow down, reports flow up.
- **Results come back for review**: Staff report back along the reporting tree, and Commander accepts the result with `crew accept`. The verdict stays on the terminal.
- **Staff remember the next session**: Staff write their own project memory, filtered to the current project and injected into the system prompt when they start. Entries have limits, secrets are refused, every change is logged and can be undone.
- **Staff are persistent**: Role, model, skills and MCP live in plain-text profiles under `~/.crew`; switching agents keeps the profile and memory, and `crew revive --all` puts staff back on their old sessions after a machine or WSL restart.
- **One program, no daemon**: The CLI, stdio MCP and the crew app backend are the same `crew` binary. The only thing added to your project is a gitignored `.crew/` for Git worktrees.

<p align="center">
  Linux CLI: <code>curl -fsSL https://github.com/singlebase-us/crew/releases/latest/download/install.sh | sh</code><br>
  Windows app: <code>powershell -ExecutionPolicy Bypass -c "irm https://github.com/singlebase-us/crew/releases/latest/download/install.ps1 | iex"</code>
</p>

## Install

1. Install crew. Windows desktop app (includes the CLI):

   ```powershell
   powershell -ExecutionPolicy Bypass -c "irm https://github.com/singlebase-us/crew/releases/latest/download/install.ps1 | iex"
   ```

   If you run crew inside WSL from the app, also install the CLI in that WSL distro with the Linux command below.

   Linux CLI:

   ```bash
   curl -fsSL https://github.com/singlebase-us/crew/releases/latest/download/install.sh | sh
   ```

2. Install the teamup skill. Run this in the Windows or WSL environment where Commander runs, and select the matching agent:

   ```bash
   npx skills add singlebase-us/crew --skill teamup --global
   ```

   Restart the agent, check that `teamup` is in its list of available skills, and then ask Commander to use it.

<details>
<summary>Requirements, platforms and other ways to install</summary>

- You need [herdr-core](https://herdr.dev/core/)'s `hc` and at least one agent (pi / Claude Code / Codex); if the crew app cannot find `hc`, it offers to install it. `crew agents` lists the supported agents, what each one can do, and whether it is installed.
- Platforms: Windows has the desktop app (with the CLI), Linux has the CLI; macOS is not available yet.
- Update: update from the app, or run `crew update`.
- Build from source: see the [FAQ](docs/faq.md#安装细节) (Chinese).
- All downloads are on [GitHub Releases](https://github.com/singlebase-us/crew/releases).

</details>

## Quick start

On first use, create a Commander: click **Create Commander** in the crew app, or on the Linux CLI run `crew hire commander --agent pi --title Commander --template commander` (use `--agent claude` or `--agent codex` for another agent). The button creates a pi-based Commander; without pi, switch its agent to Claude Code or Codex on its profile page.

1. Open a terminal managed by `hc`: in the crew app, press <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>T</kbd>; on the Linux CLI, run `hc run --bg --name work` in a terminal, then `hc attach work` to enter it (<kbd>Ctrl</kbd>+<kbd>\</kbd> detaches). Staff dispatched from a plain terminal have nowhere to report back;
2. `cd` to your working directory;
3. Type `crew` to open the staff picker, choose **commander**, and press Enter.

That starts your first staff member. After that, tell it what you want done, for example:

> Fix the CSV export bug, add a regression test, have someone review the change, and report the result back to me.

Commander splits the work, assigns tasks, and accepts the results that come back.

## How it works

```mermaid
flowchart LR
    you["You"] -->|"task"| c["Commander"]
    c -->|"crew dispatch"| a["Claude Code staff member"]
    c -->|"crew dispatch"| b["Codex staff member"]
    a -->|"report back"| c
    b -->|"report back"| c
    c -->|"accept, then report"| you
```

- **Commander** splits tasks, assigns work and accepts results. Staff report back along the reporting tree, to whoever assigned the task by default (`--report-to` changes it).
- **A staff member** is a few files under `~/.crew/staff/<name>/`: `profile.toml` (agent, model, skills, MCP, scope), `PROFILE.md` (the profile) and `memory.toml` (memory). `crew dispatch` computes the system prompt and starts the matching agent in a new terminal with `hc run`.
- **Memory** is written by staff themselves over `crew mcp`, filtered to the current project, and injected the next time they start; entries and characters have limits, secrets are refused, every change is logged and can be undone.
- **Terminals and processes stay with `hc`**: starting terminals, waiting, sending messages, reading the screen and remote machines are all herdr-core's `hc`; crew does not duplicate them and writes no files of its own into your project.

<p align="center">
  <img alt="A staff profile in the crew app: role, model, skills, MCP and memory" src="docs/img/profile.jpg">
</p>

*A staff profile: role, model, skills, MCP and memory on one page.*

## FAQ

<details>
<summary>How is crew related to herdr and hc?</summary>

crew does not replace herdr's `hc`: starting terminals, waiting, sending messages, reading the screen and remote machines all go to `hc`, and crew dispatches and revives staff through it too. crew adds the staff layer: staff profiles, project-filtered memory, reporting trees, the team flow and review. For what plain `hc` lacks, see the [FAQ](docs/faq.md#为什么需要-crew) (Chinese).

</details>

<details>
<summary>Which agents are supported?</summary>

pi, Claude Code and Codex; pi is first-class, Claude Code is nearly aligned, and Codex is supported on a best-effort basis (for example, codex cannot add skills per session). `crew agents` lists the supported agents, what each one can do, and whether it is installed; details are in the [agent handbook](docs/coding_agents/README.md) (Chinese).

</details>

<details>
<summary>Does crew change my repository?</summary>

crew's own files live in `~/.crew` (TOML and Markdown); the only addition to the repository root is a gitignored `.crew/` that holds Git worktrees (if it is not ignored yet, Commander adds it to `.gitignore` first). Staff commit code changes on their own branches, and Commander merges them after accepting; it asks before pushing. crew has no daemon, database or account, and the backend exits when the crew app closes.

</details>

## Documentation

- [FAQ](docs/faq.md) (Chinese): what crew adds over plain `hc`, what crew does not do, install details and commands
- [Agent handbook](docs/coding_agents/README.md) (Chinese): what pi, claude and codex can each do
- [Comparison with other tools](docs/comparison.md) (Chinese): what tools inside and outside the herdr ecosystem do, and where crew differs
- [Development conventions](AGENTS.md) (Chinese)

## License

[MIT](LICENSE)
