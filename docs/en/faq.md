<!-- i18n: source=docs/faq.md source-sha256=1e4879c7670f source-commit=0babb2d -->
# crew FAQ

[中文](../faq.md) | English

crew is the team layer for herdr; to get started, see the [README](../../README.md). This page holds the background the README has no room for: what crew adds over `hc` alone, what crew does not do, how it works, install details, command arguments, and common questions.

## What crew adds

- **`crew run` starts a staff member, not a bare process**: like `hc run` it starts an agent in a new hc terminal, but what starts is a staff member with a profile, a list of projects it is available in, and pinned skills; the reporting rule is written into the system prompt, and the terminal carries the staff labels.
- **Memory and handoff follow the staff member per project, and a restart can reattach**: the memory a staff member writes itself is filtered by the current project and injected, and each staff × project has one handoff that is picked up automatically the next time it starts in that project; after a machine or WSL restart, `crew revive` starts the agent again and reattaches it to the original session (`hc keep` only swaps in a shell; see the last row of [the table below](#why-crew)).
- **The staff member writes its own memory, crew checks it**: there are limits on the number of entries and on characters ([DESIGN item 8](../DESIGN.md#决定) (Chinese)), writing a secret is refused, every change is logged, and it can be undone. The check only prevents mistakes; it is not a sandbox (the staff member and crew are the same system user).
- **Team flow**: on the web, look by staff name at parent-child relations, state, who has sent `hc send` to whom, and which tools were just called. It only reads the agent's session files and never takes any body text.
- **Plain files, zero intrusion into the project**: staff data lives in `~/.crew` (TOML + Markdown) and can be read, diffed and backed up directly; nothing goes into the project repository.
- **One binary, no resident service**: the CLI, the stdio MCP and the local web page are all in the same `crew`, the web assets are compiled into the binary; `crew serve` runs in the foreground and Ctrl-C exits it.
- **People use the web, agents use the CLI and MCP**: on the web you look at and edit profiles, memory and handoffs, and hire and archive staff; agents read and write their own memory through the `crew` command or `crew mcp`. The web page only binds 127.0.0.1 and requires a token.

## Why crew

`hc` lets agents run in terminals that do not drop, wait for them, send them messages, and reach them remotely; crew does not repeat any of that. What is missing with plain `hc` is the "person" layer:

| With plain `hc` | With crew |
|---|---|
| `hc run --bg claude` starts a program; `hc templates` can write one template per role (`~/.config/herdr-core/templates/<name>.md`, one file per name), but templates are global static files: not per project, they do not grow as you use them, they carry no memory and no handoff from last time, they write no staff labels, and they cannot reattach to a session | `crew hire` creates a staff member: `profile.toml` says which agent, model, skills and projects it is available in, `PROFILE.md` holds the role profile. The terminal `crew run` starts carries the `crew.staff` and `crew.project` labels, so `hc ls --label crew.staff=reviewer` finds it |
| Every new session starts from zero; pitfalls and project conventions have to be explained again | The staff member writes memory itself with `crew mem <staff> add` (or `crew mcp`), and the next `crew run` filters it by the current project and injects it into the system prompt. Writes have limits on entries and characters, writing a secret is refused, every change is logged, and `crew mem <staff> undo` undoes it |
| Switch projects, switch agents, or come back the next day: where you left off is only in the scrollback of the old terminal | Each staff × project has one handoff (`crew handoff <staff> --from <file>`), picked up automatically the next time it starts in that project; when a staff member switches agents, it still carries the same profile, memory and handoff |
| Every assignment has to spell out "when done, report back with `hc send $HC_TERMINAL_ID`" in the task | `crew run <staff> --task task.md`: the full task becomes the first message, the reporting rule and format are already in the system prompt, and it reports to `$HC_TERMINAL_ID` by default; the instance name is `<staff>-<repo>` by default, deduplicated automatically |
| `hc ls` / `hc get` show parent-child relations and state; who sent messages to whom, and which tools were just called, only stay in each agent's session files | The team flow in `crew serve`: by staff name it draws parent-child relations and state, and reads `hc send` links and tool names out of the session files, **never taking any body text**; agents not started by `crew run` are marked "not started by crew" |
| After a machine or WSL restart: terminals with `hc keep` survive, but the lost program is replaced by a shell instead of running the original agent again; terminals without keep are recorded as `stopped_by_restart`. Either way the agent has to be started again by hand and has to find its own session to resume | `crew revive`: finds the staff terminals hc recorded as `stopped_by_restart`, starts the agent again with the same staff, directory and instance name, recomputes the system prompt from the latest profile, memory and handoff, and reattaches to the original session (terminals started by `crew run` do not enable keep) |

### What crew does not do (that goes to `hc`)

- **Start terminals, wait, send messages, read the screen, reach remote machines**: all of that is `hc`. crew's web page does not assign tasks, read the screen, or send messages.
- **Sandbox**: the check only prevents mistakes; the staff member and crew are the same system user, so editing files directly behind the CLI's back cannot be stopped.
- **A resident service, the cloud, accounts**: `crew serve` runs in the foreground and only binds 127.0.0.1.
- **Picking memory out of sessions automatically**: memory is written explicitly by the staff member, few and accurate, every entry traceable and undoable.

## How it works

<!-- i18n: translated-code -->
```mermaid
flowchart LR
    U["You / Commander"] -->|"crew hire / run"| CLI["crew CLI"]
    U -->|browser| WEB["crew serve web page"]
    CLI --> D[("~/.crew<br/>staff · memory · handoff")]
    WEB --> D
    CLI -->|"hc run"| HC["herdr hc"]
    HC --> A["pi / claude / codex staff"]
    A -->|"crew mem / crew mcp"| D
```

- A **staff member** is a few files under `~/.crew/staff/<name>/`: `profile.toml` (which agent, model, skills, scope), `PROFILE.md` (the role profile), `memory.toml` (memory), `memory.log` (the change log), `handoffs/` (handoffs by project).
- **Starting**: `crew run` computes the system prompt on the fly (member protocol + profile + this project's memory and handoff) and uses `hc run` to start the matching agent in a new terminal.
- The three entry points share one library: people use the web, pi staff use the command line, claude / codex staff use `crew mcp` (stdio). Details in [DESIGN.md](../DESIGN.md) (Chinese).

## Install details

| Dependency | Purpose |
|---|---|
| herdr-core's `hc` | crew assigns and reattaches through it: `crew run --task`, `crew revive`, and the on-duty instances, team flow and archive on the web page. Without it you can only hire, edit memory and handoffs, and open an interactive session in the current terminal (`crew run` without `--task`). Verified on hc 0.1.21 / 0.1.22 |
| at least one of pi / claude / codex | the coding agent the staff member actually runs (`crew agents` tells you whether it was found) |
| Rust ≥ 1.89 | builds `crew` |
| Node ≥ 22.12, pnpm 10 | builds the embedded web page (assets are not in the repository, they must exist before compiling) |

- If `make web` was not run first, cargo fails in the `build.rs` step with "missing web assets" and tells you to run it first.
- After installing, `crew --version` should print `crew 0.0.1`; if not, another program of the same name is found first on `PATH`: put `~/.cargo/bin` ahead of it, or call crew by its absolute path.
- Windows installer: cross-compile on Linux / WSL; needs `mingw-w64` and `rustup target add x86_64-pc-windows-gnu`; without NSIS installed the script fetches it into `target/tools/nsis` with `apt-get download`, no sudo needed.
- The installer installs per user into `%LOCALAPPDATA%\Programs\crew\` and brings the desktop shell plus a matching `crew.exe`; on start you choose "This PC" or one WSL distribution (the crew inside WSL you install yourself). On native Windows the data is in `%USERPROFILE%\.crew`, a separate copy from `~/.crew` inside WSL. See [arch/03-deploy.md](../arch/03-deploy.md) (Chinese).
- `crew serve` only listens on 127.0.0.1, runs in the foreground, and Ctrl-C exits it. After that you can edit profiles, memory and handoffs, and hire and archive staff on the web page; assigning and sending messages still go through `crew run` and `hc`.
- Platforms: macOS uses the same unix code path as Linux and has not been measured on a Mac yet. Agent differences are listed by `crew agents` (for example codex cannot append skills per session); details in [coding_agents/](coding_agents/README.md).

## Common command arguments

| Command | Purpose |
|---|---|
| `crew hire` | create a staff member, or import one with `--from <directory>` |
| `crew staff [name]` | list the staff members available in the current directory, or show one |
| `crew run <staff>` | start: `--task` assigns to a new hc terminal, `--dry-run` only prints |
| `crew revive` | after a machine / WSL restart, reattach stopped staff members to their original sessions |
| `crew mem <staff> list\|add\|update\|retire\|undo\|log` | look at and change memory |
| `crew handoff <staff> --from <file or ->` | save the handoff for the current project |
| `crew agents` | the supported agents and what each of them can do |
| `crew lint` | check the data directory |
| `crew mcp` | serve stdio MCP as one staff member (for claude / codex) |
| `crew serve` | the local web page |

Exit code `3` means an external command (hc, git, agent) failed.

## Other questions

**`hc templates` can already define a role like reviewer, so why crew?**
Templates are one file per name, but they are all global static files: not per project, and they do not grow as you use them. A crew staff member also has its own memory (filtered by project), one handoff per project, a list of available projects and pinned skills, identity labels on its terminal, and can be reattached to its original session by `crew revive` after a restart. Tasks that are not agent work (running tests, starting services) still go through `hc run`; agent staff always go through `crew run`.

**Why not just write it in AGENTS.md for the agent to read?**
AGENTS.md is one file in the project that all agents read together, which suits project conventions; crew covers the three things AGENTS.md does not:
1. Memory belongs to one staff member, entries can be limited to a project, and on start only entries not limited to a project plus this project's entries are injected (`crew mem <staff> list` lists exactly these by default);
2. writes have limits on entries and characters, writing a secret is refused, every change is logged and `crew mem <staff> undo` undoes it;
3. each staff × project has one handoff, picked up automatically on the next start; after a restart `crew revive` reattaches the original session.

crew writes no files into the project; the project's own AGENTS.md is still read by the agent as before.

**What is the difference from firstmate?**
From firstmate's README (snapshot 2026-11-25, not tested): firstmate dispatches tasks, one throwaway worktree per task, delivering a PR, a local merge, or a research report; crew dispatches staff members, and after the task the staff member is still there, starting next time with this project's memory and the last handoff. firstmate also has optional resident secondmates and its own memory governance; details in the appendix. For other tools in the herdr ecosystem see [comparison.md](comparison.md#inside-the-herdr-ecosystem).

**What about orchestration or memory tools outside herdr, such as OpenRig or claude-mem?**
See [comparison.md](comparison.md#outside-the-herdr-ecosystem) (put together from each product's README, not tested).

**Memory tools record automatically; crew makes the staff member write its own. Isn't that a step back?**
It is a trade-off. Automatic capture takes in a lot and easily piles up into noise; crew only takes entries the staff member writes on purpose, with limits, and every change can be traced and undone. Using it together with automatic-capture tools has not been measured.

**Calling the agent a "staff member" — isn't that anthropomorphic?**
"Staff member" is only a data unit: a few files under `~/.crew/staff/<name>/`. Everything above is something you can check: limits, the log, undo, files.
