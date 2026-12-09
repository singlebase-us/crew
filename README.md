<!-- i18n: source=README.zh-CN.md source-sha256=ad9e9ad8bf5a source-commit=3397cdb -->
<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/img/hero-dark.png">
    <img alt="crew's staff page: the staff list on the left, one staff member's profile on the right" src="docs/img/hero-light.png">
  </picture>
</p>

<p align="center">
  English | <a href="README.zh-CN.md">简体中文</a>
</p>

**The crew app is an agentic IDE**: one desktop window whose workspace of tabs and split panes holds terminals, staff profiles and memory, the team flow graph and settings, with coding agents working next to your own shells.

**`crew` is a coding-agent team orchestrator**: it hires staff (profiles, memory, pinned skills and MCP servers), assigns tasks to pi, claude and codex, organizes them along a report tree with talking rules, and accepts their reports; the terminals run on herdr's<!-- link: public herdr URL pending from the user --> `hc`.

One program; the data is plain files under `~/.crew`. A project repository only gets a `.crew/` directory, ignored by `.gitignore`, that holds git worktrees.

Three entry points:

- **the crew app**, for you: watch terminals and staff in the workspace, edit profiles and memory, hire and delete staff, and see on the flow graph who reports to whom and what each one is doing;
- **the `crew` command and `crew mcp`**, for agents: assign tasks, bring staff back, accept reports; staff read and write their own memory and update their own "doing" line through MCP;
- **`hc`**, for terminals: crew starts staff through it; waiting, sending messages and reading screens are still plain `hc`.

## Install

> [!TIP]
> **Just tell your agent:** *"Install crew from source following the README, then run `crew --version`."*

There is no release page yet; build from source. You need `hc` from herdr-core (verified on 0.1.21 / 0.1.22), at least one of pi / claude / codex, and Rust ≥ 1.89; building the crew app also needs Node ≥ 22.12 and pnpm 10. If the crew app cannot find `hc`, it offers to install it.

```bash
make install-linux       # installs ~/.cargo/bin/crew (release) and prints crew --version
crew --version           # crew 0.0.1
```

To build without installing: `make release`; the binary is `release/crew` under cargo's target directory. The command line itself needs no Node.

### The crew app (Windows installer)

Cross-compile on Linux or WSL; prerequisites are in [install details](docs/faq.md#安装细节) (Chinese):

```bash
make desktop-installer   # produces <cargo target dir>/installer/crew-<version>-x64-setup.exe
make install             # WSL only: installs on this Linux and on this Windows (one side only: make install-linux / make install-windows)
```

Open **crew** from the Start menu; on the first start pick "This computer" or a WSL distribution, after that it opens straight into the workspace. The app starts `crew serve --stdio` in the background and the page talks to it only through the app: no port, no browser.

## Quick start

1. In the crew app, press <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>T</kbd> to open a new terminal;
2. `cd` to your working directory;
3. Type `crew` to open the staff picker, choose **commander** and press Enter.

That starts your first staff member. From then on, tell it what you want done: it splits the work, assigns it and accepts it.

## Your first staff member

> [!TIP]
> **Just tell your agent:** *"Hire a code reviewer named reviewer on pi."*

To try it without touching `~/.crew`, first `export CREW_HOME=$(mktemp -d)`.

```bash
crew hire reviewer --agent pi --title "Code reviewer"
crew staff               # reviewer  Code reviewer  pi  global  0
```

- **Profile**: under `~/.crew/staff/reviewer/`; `profile.toml` says which agent, model, reasoning effort and skills, `PROFILE.md` is the job description. Both can be edited on the staff page of the app too.
- **Where it is available**: `--scope project --project <path>` shows the staff member only in some projects; `crew staff` lists only the staff available in the current directory.
- **Pinned skills and MCP**: `--skill` and `--mcp` are added on top of the agent's own and carried on every start. For the differences between the three agents, see the [agent handbook](docs/coding_agents/README.md) (Chinese).
- **Commander**: `--template commander` hires a staff member with `role = "commander"`, who splits work, assigns it and accepts it following the teamup handbook (`skills/teamup/`).

## Assign, report and accept

> [!TIP]
> **Just tell your agent:** *"Have reviewer review this branch and report back to me."* After a restart: *"Bring back all the stopped staff."*

```bash
crew dispatch reviewer --task task.md --dry-run   # print the full hc command and system prompt, start nothing
crew dispatch reviewer --task task.md             # start in a new hc terminal with the task file as the first message
crew run reviewer                                 # interactive session in this terminal (arguments after the name go to the agent)
crew brief                                        # staff on duty: status, what they are doing, who they report to, task and report
crew accept <address> --report report.md          # accept: read the report header, label the terminal with the verdict
crew revive                                       # list staff stopped by a restart; --all brings them all back
```

- **Report tree**: dispatching records who the instance reports to (`--report-to`, the dispatcher by default; a Commander is stored as `^commander`, so a new Commander session is still found) and the flow graph draws it. `crew report-to` changes it; `--liaison` names a peer it may talk to directly for this task.
- **Talking rules**: part of the protocol in the system prompt: tasks go down, reports go up, peers only through a liaison, review findings go to the reviewer's report target.
- **Doing**: one line per instance (the task title by default); staff update their own through MCP `crew_doing`, and the app's sidebar and `crew brief` show it.
- **Easy to find**: the instance name defaults to `<staff>-<repo>` and is de-duplicated; the terminal carries staff labels, so `hc ls --label crew.staff=reviewer` finds it.
- **Worktrees**: `--cwd <dir>` starts in another directory; worktrees of one repository share the project memory. crew's own convention is `.crew/worktrees/<slug>` under the project root (ignored by the project's `.gitignore`); naming and workflow are in the "Git · worktree" section of [AGENTS.md](AGENTS.md) (Chinese).
- **After a restart**: `crew revive` starts the agent again with the same staff member, directory and instance name, recomputes the system prompt from the latest profile and memory, and resumes the old session.

## Memory

> [!TIP]
> **Just tell your agent:** *"Remember this: tests assert the full argv."*

Staff write their own memory, and it comes with them on the next start.

```bash
crew mem reviewer add "Tests assert the full argv" --title "When writing tests: assert the full argv" --project .
crew mem reviewer list
```

- **Per project**: entries with `--project` are injected only in that project; the rest go everywhere.
- **Guarded**: entry count and size are capped, entries that contain secrets are refused, and an entry too close to an existing one needs confirming; every change is logged, and `crew mem reviewer undo` reverts the last one.
- **Kept across agents**: a staff member who switches agents keeps the same profile and memory.
- **Staff write through MCP**: on every start crew registers `crew mcp` for pi, claude and codex, for that session only; inside a staff session the `crew` command is read-only.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/img/memory-dark.png">
  <img alt="A staff member's memory page: an input for new entries and the usage at the top, then entries tagged with source and date" src="docs/img/memory-light.png">
</picture>

## The crew app

> [!TIP]
> Open **crew** from the Start menu or your applications menu.

- **Workspace**: tabs and split panes put terminals, staff pages, the flow graph and settings side by side, like an IDE; a single click opens a preview tab, a double click keeps it; the layout is remembered per project.
- **Terminals**: click an on-duty instance or a shell in the sidebar to open its hc terminal in a tab; `Ctrl+Shift+T` or "+" opens a new shell; the context menu copies, pastes, selects all and clears.
- **Staff pages**: profile, memory, log and `profile.toml` are all editable; hiring, renaming and deleting staff and the data directory's lint findings are here too.
- **Flow graph**: edges follow the report tree, nodes show status and what each one is doing, and the path that is working lights up. It only reads the agents' session files, never their contents.
- **Settings**: interface language and theme, interface font and zoom, terminal font and colours, where crew runs (this computer / a WSL distribution).

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/img/flow-dark.png">
  <img alt="The flow graph: a few staff under the Commander, the working path highlighted, each node marked with its status" src="docs/img/flow-light.png">
</picture>

## Commands

| Command | What it does |
|---|---|
| `crew hire <name>` | Create a staff member; `--agent`, `--title`, `--scope`, `--skill`, `--template` and more go into the profile, `--from <dir>` imports one |
| `crew staff [name]` | List the staff available in the current directory, or show one |
| `crew rename <old> <new>` / `crew delete <name>` | Rename / delete a staff member |
| `crew dispatch <staff> --task <file>` | Assign a task in a new hc terminal; `--report-to`, `--liaison`, `--doing`, `--cwd`, `--name`, `--dry-run` |
| `crew run <staff> [args…]` | Interactive session in this terminal; arguments after the name go to the agent |
| `crew brief` | Staff on duty; `--all` lists everyone |
| `crew accept <address> --report <file>` | Accept a report and label the terminal with the verdict |
| `crew report-to <instance> <target>` / `crew doing <instance> <text>` | Change who an instance reports to (and tell it) / change its "doing" line |
| `crew revive [instance…]` | List staff stopped by a restart; give names or `--all` to bring them back |
| `crew mem <staff> …` | Memory: `list`, `search`, `show`, `add`, `update`, `retire`, `undo`, `log` |
| `crew agents` | Supported agents, whether each is found here, what each can do |
| `crew lint` | Check the data directory |
| `crew prompt` | The pre-rendered prompts a direct `pi --commander` reads |
| `crew mcp` | stdio MCP as one staff member; registered automatically on start, no need to run it by hand |

`crew serve` is the crew app's backend; the app starts it, and `crew --help` does not list it. Full options: `crew <command> --help`. List and show commands all take `--json`. Exit codes: `0` success, `1` validation failure or refusal, `2` usage error, `3` external command failed.

## Small and fast

| | |
|---|---|
| Program | 6.1 MiB (`make release`, 2026-12-03; the interface ships in the crew app, not in this program) |
| `crew staff` (20 staff, 10 memory entries each) | 2 ms (2026-11-26) |

Measured on an Intel i7-14650HX laptop under WSL2.

## Documentation

- [FAQ](docs/faq.md) (Chinese): what crew adds over plain `hc`, what crew does not do, install details
- [agent handbook](docs/coding_agents/README.md) (Chinese): what pi, claude and codex can each do
- [compared with other tools](docs/comparison.md) (Chinese)
- [design decisions](docs/DESIGN.md) (Chinese), [modules and acceptance](docs/PLAN.md) (Chinese), [architecture diagrams](docs/arch/) (Chinese), [open questions](docs/QUESTIONS.md) (Chinese)
- [development conventions](AGENTS.md) (Chinese)

## License

TBD.
