<!-- i18n: source=README.zh-CN.md source-sha256=deb5fda9c11d source-commit=0babb2d -->
<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/img/hero-dark.png">
    <img alt="crew's staff page: the staff list on the left, one staff member's profile on the right" src="docs/img/hero-light.png">
  </picture>
</p>

<p align="center">
  English | <a href="README.zh-CN.md">简体中文</a>
</p>

crew turns the coding agents herdr<!-- link: public herdr URL pending from the user --> starts into staff members: each one has a profile and its own memory, comes on duty with the last handoff from this project, and is reattached to its original session after a machine restart. The command line, MCP and the local web page are one program. The data is plain files under `~/.crew`: no account, no resident service, nothing put in the project repository.

`0.0.1` early release: commands and `--json` structures may still change · needs herdr-core (`hc`) · Linux / Windows / WSL2 (macOS not measured yet)

Everything is done in one of three places:

- **the web page**, for you: look at staff, edit profiles, memory and handoffs, hire and archive, see who is working for whom;
- **the `crew` command and `crew mcp`**, for agents: assign and reattach, and staff read and write their own memory and handoffs here;
- **`hc`**, for terminals: crew starts staff through it, and waiting, sending messages and reading the screen still go through `hc`.

## Install

> [!TIP]
> **Just ask your agent:** *"install crew from source as the README says, then run `crew --version`."*

There is no release page yet, so install from source. You need herdr-core's `hc` (verified on 0.1.21 / 0.1.22), at least one of pi / claude / codex, and Rust ≥ 1.89, Node ≥ 22.12, pnpm 10.

<!-- i18n: translated-code -->
```bash
make web                 # build the embedded web page, produces web/dist/
cargo install --path .   # installs into ~/.cargo/bin/crew
crew --version           # crew 0.0.1
```

To build without installing: `make release`, the output is in `target/release/crew`.

### Windows installer

Cross-compile on Linux or WSL; prerequisites are in [install details](docs/en/faq.md#install-details):

<!-- i18n: translated-code -->
```bash
make desktop-installer   # produces target/installer/crew-<version>-x64-setup.exe
```

What you install is a desktop window; on start you choose "This PC" or one WSL distribution.

## The first staff member

> [!TIP]
> **Just ask your agent:** *"hire a code reviewer named reviewer, using pi."*

To try it out without touching `~/.crew`, run `export CREW_HOME=$(mktemp -d)` first.

<!-- i18n: translated-code -->
```bash
crew hire reviewer --agent pi --title "Code reviewer"
crew staff               # reviewer	Code reviewer	pi	global	0
```

- **Profile**: under `~/.crew/staff/reviewer/`, `profile.toml` says which agent, model and skills to use, `PROFILE.md` holds the role description. You can edit both on the web page.
- **Where it can be used**: `--scope project --project <path>` makes a staff member appear only in some projects; `crew staff` lists only the staff available in the current directory.
- **Pinned skills and MCP**: `--skill` and `--mcp` are added on top of the agent's own and carried on every start. For the differences between the three agents, see the [agent handbook](docs/en/coding_agents/README.md).

## Assign and reattach

> [!TIP]
> **Just ask your agent:** *"have reviewer review this branch and report back when done."* After a restart: *"bring back all the staff that stopped."*

<!-- i18n: translated-code -->
```bash
crew run reviewer --task task.md --dry-run   # only prints the full hc command and system prompt, starts nothing
crew run reviewer --task task.md             # starts on duty in a new hc terminal; the whole task file is the first message
crew run reviewer                            # without --task: an interactive session in the current terminal
crew revive                                  # lists the staff stopped by a restart; add --all to bring them all back
```

- **Reporting**: the reporting rule is in the system prompt, and reports go to the terminal that assigned the task by default; `--report-to` changes that.
- **Finding it**: the instance name is `<staff>-<repo>` by default, deduplicated automatically; terminals carry the staff label, so `hc ls --label crew.staff=reviewer` finds it.
- **Worktrees**: `--cwd <directory>` starts in another directory; worktrees of the same repository share one handoff and one set of project memory.
- **After a restart**: `crew revive` starts the agent again with the same staff, directory and instance name, recomputes the system prompt from the latest profile, memory and handoff, and reattaches it to the original session.

## Memory and handoff

> [!TIP]
> **Just ask your agent:** *"remember this: tests should assert the full argv."* Before you finish: *"write the handoff so you can pick it up next time."*

Staff write their own memory and handoffs, and they are carried automatically the next time they start in the same project.

<!-- i18n: translated-code -->
```bash
crew mem reviewer add "assert the full argv in tests" --project .
crew mem reviewer list
crew handoff reviewer --from handoff.md
```

- **Carried per project**: memory added with `--project` is injected only in that project; the rest comes everywhere.
- **Checked**: there are limits on entries and characters, and a write with a secret is refused; every change is logged, and `crew mem reviewer undo` undoes the last one.
- **One handoff per project**: when a staff member switches agents, it still carries the same profile, memory and handoff.
- **pi uses the command, claude and codex use MCP**: on start crew registers `crew mcp` for them, for that session only.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/img/memory-dark.png">
  <img alt="A staff member's memory page: the new-memory box and usage at the top, each memory below tagged with its source and date" src="docs/img/memory-light.png">
</picture>

## Web page and team flow

> [!TIP]
> **Just ask your agent:** *"open the crew web page."*

<!-- i18n: translated-code -->
```bash
crew serve               # prints http://127.0.0.1:7878/?token=… with a token and opens the browser
```

- **Staff page**: profiles, memory, log and handoff can all be edited in place; hiring, archiving and data-directory problems are here too.
- **Team flow**: by staff name, it draws who started whom, who is busy or idle, who sent a message to whom, and which tool was just called. It only reads the agent's session files and never takes body text.
- **Local only**: it binds 127.0.0.1, every request needs the token; it runs in the foreground and Ctrl-C exits.
- **The web page does not assign work**: it starts no terminals and sends no messages; those still go through `crew run` and `hc`.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/img/flow-dark.png">
  <img alt="Team flow: staff hanging under Commander, the active path highlighted, each node labeled with its state" src="docs/img/flow-light.png">
</picture>

## Commands

| Command | What it does |
|---|---|
| `crew hire <name>` | create a staff member; `--agent`, `--title`, `--scope`, `--skill` and the rest go into the profile, `--from <directory>` imports one |
| `crew staff [name]` | list the staff available in the current directory, or show one |
| `crew run <staff>` | start on duty; `--task <file>` assigns to a new hc terminal, `--dry-run` only prints |
| `crew revive [instance…]` | list the staff stopped by a restart; pass instance names or `--all` to reattach |
| `crew mem <staff> …` | memory: `list`, `search`, `add`, `update`, `retire`, `undo`, `log` |
| `crew handoff <staff> --from <file>` | save the handoff for the current project; `--from -` reads standard input |
| `crew agents` | supported agents, whether each was found here, and what each can do |
| `crew lint` | check the data directory |
| `crew mcp` | serve stdio MCP as a staff member; registered automatically on start, so you never run it by hand |
| `crew serve` | the local web page; `--port` changes the port, `--no-open` does not open the browser |

For all arguments, see `crew <command> --help`. List and view commands all support `--json`. Exit codes: `0` success, `1` validation failure or refusal, `2` usage error, `3` an external command failed.

## Small and fast

| | |
|---|---|
| Binary | 5.7 MiB, the web page is inside |
| `crew staff` (20 staff, 10 memory entries each) | 2 ms |
| `crew serve`, from start to printing the address | 5 ms |
| `crew serve` memory | 4.4 MB idle, 6.7 MB after opening the web page and serving about 60 requests |

Measured on a laptop with an Intel i7-14650HX in WSL2, built with `make release`, 2026-11-26.

## Documentation

- [FAQ](docs/en/faq.md): what crew adds over plain `hc`, what crew does not do, install details
- [agent handbook](docs/en/coding_agents/README.md): what pi, claude and codex can each do
- [compared with other tools](docs/en/comparison.md)
- [design decisions](docs/DESIGN.md) (Chinese), [modules and acceptance](docs/PLAN.md) (Chinese), [architecture diagrams](docs/arch/) (Chinese), [open questions](docs/QUESTIONS.md) (Chinese)
- [development conventions](AGENTS.md) (Chinese)

## License

TBD.
